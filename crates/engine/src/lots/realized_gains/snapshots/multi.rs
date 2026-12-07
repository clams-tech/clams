#![doc = "Single-scan multi-fiat policy snapshot replay sharing one SQLite journal stream across fiats."]

use clams_ledger::Timestamp;
use clams_lots::{GainsLedger, PolicySchedule, SelectionPolicy};
use clams_rates::FiatCode;
use clams_reports::{ReportCoverage, ReportIssue, ReportIssueKind};
use clams_storage_sqlite::api::journal::JournalReadLimits;

use super::{
    PolicySnapshotRequest, PolicySnapshotRun, SnapshotCutoff, build_stream, replay_event_slice,
};
use crate::lots::cutover_allocations::attach;
use crate::lots::folded::FoldRun;
use crate::lots::{LotsError, LotsRequest, check_cancelled};
use crate::{CancellationToken, EngineRead};

pub(in crate::lots) struct PolicySnapshotMultiRequest<'a> {
    pub(in crate::lots) fiats: &'a [FiatCode],
    pub(in crate::lots) policy: &'a PolicySchedule,
    pub(in crate::lots) network: Option<String>,
    pub(in crate::lots) as_of: Timestamp,
    pub(in crate::lots) cutoffs: &'a [Timestamp],
    pub(in crate::lots) read_limits: JournalReadLimits,
}

struct FiatState<'a, 'engine> {
    run: FoldRun<'a, 'engine>,
    stream: super::Stream<'a, 'engine>,
    ledger: GainsLedger,
    schedule: PolicySchedule,
    remaining: &'a [Timestamp],
    captured: Vec<SnapshotCutoff>,
}

impl EngineRead<'_> {
    #[doc = "Replays one shared SQLite journal scan across multiple reporting fiats in memory."]
    pub(in crate::lots) fn replay_policy_snapshots_multi(
        &self,
        request: &PolicySnapshotMultiRequest<'_>,
        cancellation: &CancellationToken,
    ) -> Result<Vec<PolicySnapshotRun>, LotsError> {
        if request.fiats.is_empty() {
            return Ok(Vec::new());
        }
        if request.fiats.len() == 1
            && let Some(fiat) = request.fiats.first()
        {
            return self
                .replay_policy_snapshots(
                    &PolicySnapshotRequest {
                        fiat,
                        policy: request.policy,
                        network: request.network.clone(),
                        as_of: request.as_of,
                        cutoffs: request.cutoffs,
                        read_limits: request.read_limits,
                    },
                    cancellation,
                )
                .map(|run| vec![run]);
        }
        check_cancelled(cancellation)?;
        let stored = self.lot_designations()?;
        let designations = stored
            .iter()
            .map(crate::lots::designations::policy)
            .collect::<Result<Vec<_>, _>>()?;
        let allocations = self.cutover_allocations()?;
        let lots_requests = request
            .fiats
            .iter()
            .map(|fiat| {
                LotsRequest::registered(
                    self,
                    fiat,
                    SelectionPolicy::Fifo,
                    request.network.clone(),
                    Some(request.as_of),
                    request.read_limits,
                )
            })
            .collect::<Result<Vec<_>, _>>()?;
        let mut states = build_states(
            self,
            request,
            &lots_requests,
            &designations,
            &allocations,
            cancellation,
        )?;
        replay_shared_pages(&mut states, cancellation)?;
        finish_states(states)
    }
}

fn build_states<'a, 'engine>(
    read: &'a EngineRead<'engine>,
    request: &'a PolicySnapshotMultiRequest<'a>,
    lots_requests: &'a [LotsRequest],
    designations: &[clams_lots::Designation],
    allocations: &[clams_storage_sqlite::api::cutover_allocations::CutoverAllocation],
    cancellation: &'a CancellationToken,
) -> Result<Vec<FiatState<'a, 'engine>>, LotsError> {
    let mut states = Vec::with_capacity(request.fiats.len());
    for (fiat, lots) in request.fiats.iter().zip(lots_requests) {
        let run = FoldRun::start(read, lots, cancellation, None)?;
        let (schedule, unapplied) = attach(request.policy, allocations, |custody| {
            run.holds_custody(custody)
        })?;
        let single_req = PolicySnapshotRequest {
            fiat,
            policy: request.policy,
            network: request.network.clone(),
            as_of: request.as_of,
            cutoffs: request.cutoffs,
            read_limits: request.read_limits,
        };
        let stream = build_stream(
            read,
            &single_req,
            lots,
            &run,
            &schedule,
            unapplied.issues()?,
        )?;
        let ledger = GainsLedger::new(
            schedule.clone(),
            run.scope.clone(),
            designations.to_vec(),
            usize::MAX,
        )?;
        states.push(FiatState {
            run,
            stream,
            ledger,
            schedule,
            remaining: request.cutoffs,
            captured: Vec::with_capacity(request.cutoffs.len()),
        });
    }
    Ok(states)
}

fn replay_shared_pages(
    states: &mut [FiatState<'_, '_>],
    cancellation: &CancellationToken,
) -> Result<(), LotsError> {
    while let Some(first) = states.first_mut() {
        let Some(page) = first.run.read_next_journal_page()? else {
            break;
        };
        let page_peers = first.run.load_page_peers(&page)?;
        for state in states.iter_mut() {
            check_cancelled(cancellation)?;
            let folded_events = state.run.fold_loaded_page(&page, &page_peers)?;
            replay_event_slice(
                &mut state.stream,
                &state.run,
                &mut state.ledger,
                &folded_events,
                &mut state.remaining,
                &mut state.captured,
                cancellation,
            )?;
        }
    }
    Ok(())
}

fn finish_states(states: Vec<FiatState<'_, '_>>) -> Result<Vec<PolicySnapshotRun>, LotsError> {
    let mut results = Vec::with_capacity(states.len());
    for mut state in states {
        for issue in state.ledger.cutover_issues() {
            state.stream.issues.push(ReportIssue::try_new(
                &format!("gains-policy-cutover:{}", issue.at.to_rfc3339()),
                ReportIssueKind::NeedsReview,
                &issue.problem.to_string(),
            )?);
        }
        let (_, final_snapshot) = state.ledger.finish_with_snapshot()?;
        let folded = state.run.finish()?;
        let coverage = ReportCoverage::new(
            folded.coverage.input(),
            [folded.coverage.issues(), &state.stream.issues].concat(),
        );
        for cutoff in state.remaining {
            state.captured.push(SnapshotCutoff {
                as_of: *cutoff,
                totals: final_snapshot.totals.clone(),
                coverage: coverage.clone(),
            });
        }
        results.push(PolicySnapshotRun {
            final_snapshot,
            cutoffs: state.captured,
            folded,
            coverage,
            policy: state.schedule,
        });
    }
    Ok(results)
}
