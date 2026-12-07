#![doc = "Replays a gains policy schedule to capture point-in-time ledger snapshots for holdings and portfolio history."]

mod multi;
pub(in crate::lots) use multi::PolicySnapshotMultiRequest;

use clams_ledger::{Amount, Timestamp};
use clams_lots::{
    Basis, CostMethod, EvidenceRef, FoldEvent, GainsLedger, InventoryOrigin, LedgerSnapshot,
    LotTotals, PolicySchedule, SelectionPolicy,
};
use clams_rates::{CurrencyPair, FiatCode};
use clams_reports::realized_gains::{GainsLimits, GainsProjector, GainsRange};
use clams_reports::{ReportCoverage, ReportIssue, ReportIssueKind};
use clams_storage_sqlite::api::journal::JournalReadLimits;

use super::build::Stream;
use super::other_assets::OtherAssets;
use super::replay::attached_fee;
use super::summary::event_time;
use super::types::RealizedGainsError;
use crate::lots::cutover_allocations::attach;
use crate::lots::folded::{FoldRun, Folded, snapshot};
use crate::lots::rate_cache::RateCache;
use crate::lots::{LotsError, LotsRequest, check_cancelled};
use crate::{CancellationToken, EngineRead};

pub(in crate::lots) struct SnapshotCutoff {
    pub(in crate::lots) as_of: Timestamp,
    pub(in crate::lots) totals: LotTotals,
    pub(in crate::lots) coverage: ReportCoverage,
}

pub(in crate::lots) struct PolicySnapshotRun {
    pub(in crate::lots) final_snapshot: LedgerSnapshot,
    pub(in crate::lots) cutoffs: Vec<SnapshotCutoff>,
    pub(in crate::lots) folded: Folded,
    pub(in crate::lots) coverage: ReportCoverage,
    pub(in crate::lots) policy: PolicySchedule,
}

pub(in crate::lots) struct PolicySnapshotRequest<'a> {
    pub(in crate::lots) fiat: &'a FiatCode,
    pub(in crate::lots) policy: &'a PolicySchedule,
    pub(in crate::lots) network: Option<String>,
    pub(in crate::lots) as_of: Timestamp,
    pub(in crate::lots) cutoffs: &'a [Timestamp],
    pub(in crate::lots) read_limits: JournalReadLimits,
}

impl EngineRead<'_> {
    pub(in crate::lots) fn replay_policy_snapshots(
        &self,
        request: &PolicySnapshotRequest<'_>,
        cancellation: &CancellationToken,
    ) -> Result<PolicySnapshotRun, LotsError> {
        check_cancelled(cancellation)?;
        let stored = self.lot_designations()?;
        let designations = stored
            .iter()
            .map(crate::lots::designations::policy)
            .collect::<Result<Vec<_>, _>>()?;
        let allocations = self.cutover_allocations()?;
        let lots = LotsRequest::registered(
            self,
            request.fiat,
            SelectionPolicy::Fifo,
            request.network.clone(),
            Some(request.as_of),
            request.read_limits,
        )?;
        let mut run = FoldRun::start(self, &lots, cancellation, None)?;
        let (schedule, unapplied) = attach(request.policy, &allocations, |custody| {
            run.holds_custody(custody)
        })?;
        let mut stream = build_stream(self, request, &lots, &run, &schedule, unapplied.issues()?)?;
        let mut ledger = GainsLedger::new(
            schedule.clone(),
            run.scope.clone(),
            designations,
            usize::MAX,
        )?;
        let mut remaining = request.cutoffs;
        let mut captured = Vec::with_capacity(request.cutoffs.len());
        replay_pages(
            &mut stream,
            &mut run,
            &mut ledger,
            &mut remaining,
            &mut captured,
            cancellation,
        )?;
        for issue in ledger.cutover_issues() {
            stream.issues.push(ReportIssue::try_new(
                &format!("gains-policy-cutover:{}", issue.at.to_rfc3339()),
                ReportIssueKind::NeedsReview,
                &issue.problem.to_string(),
            )?);
        }
        let (_, final_snapshot) = ledger.finish_with_snapshot()?;
        let folded = run.finish()?;
        let coverage = ReportCoverage::new(
            folded.coverage.input(),
            [folded.coverage.issues(), &stream.issues].concat(),
        );
        for cutoff in remaining {
            captured.push(SnapshotCutoff {
                as_of: *cutoff,
                totals: final_snapshot.totals.clone(),
                coverage: coverage.clone(),
            });
        }
        Ok(PolicySnapshotRun {
            final_snapshot,
            cutoffs: captured,
            folded,
            coverage,
            policy: schedule,
        })
    }
}

fn build_stream<'read, 'engine>(
    read: &'read EngineRead<'engine>,
    request: &PolicySnapshotRequest<'_>,
    lots: &LotsRequest,
    run: &FoldRun<'_, '_>,
    schedule: &PolicySchedule,
    issues: Vec<ReportIssue>,
) -> Result<Stream<'read, 'engine>, LotsError> {
    let order = schedule.first().order();
    let reference = EvidenceRef::try_new(&snapshot(&run.generation, order, run.network()))?;
    let projector = GainsProjector::try_new(
        run.scope.clone(),
        order,
        InventoryOrigin::Inception {
            reference: reference.clone(),
        },
        GainsRange::all(),
        reference,
        GainsLimits::try_new(usize::MAX, usize::MAX, u64::MAX, u64::MAX)?,
    )?;
    let other = if schedule
        .policies()
        .any(|policy| policy.method() == CostMethod::PortfolioProportional)
    {
        map_error(OtherAssets::load(
            read,
            &lots.owned_accounts,
            request.read_limits,
        ))?
    } else {
        None
    };
    let zero_basis = Amount::zero(run.scope.basis_precision())?;
    Ok(Stream {
        read,
        schedule: schedule.clone(),
        pair: CurrencyPair::btc_to(request.fiat.clone()),
        cached_rates: RateCache::new(),
        range: GainsRange::all(),
        record_disposals: false,
        projector,
        disposals: Vec::new(),
        rate_gap_disposals: 0,
        provisional_disposals: 0,
        disallowed_loss: zero_basis,
        fee_cost: zero_basis,
        opening_snapshot: None,
        closing_snapshot: None,
        acquired_quantity: Amount::from_msats(0),
        acquired_basis: Basis::Known(zero_basis),
        other,
        other_asset_issue_raised: false,
        issues,
    })
}

fn replay_pages(
    stream: &mut Stream<'_, '_>,
    run: &mut FoldRun<'_, '_>,
    ledger: &mut GainsLedger,
    remaining: &mut &[Timestamp],
    captured: &mut Vec<SnapshotCutoff>,
    cancellation: &CancellationToken,
) -> Result<(), LotsError> {
    while let Some(page) = run.next_page()? {
        replay_event_slice(
            stream,
            run,
            ledger,
            &page,
            remaining,
            captured,
            cancellation,
        )?;
    }
    Ok(())
}

fn replay_event_slice(
    stream: &mut Stream<'_, '_>,
    run: &FoldRun<'_, '_>,
    ledger: &mut GainsLedger,
    page: &[FoldEvent],
    remaining: &mut &[Timestamp],
    captured: &mut Vec<SnapshotCutoff>,
    cancellation: &CancellationToken,
) -> Result<(), LotsError> {
    check_cancelled(cancellation)?;
    let cross = map_error(stream.cross_custody_fees(page, run))?;
    let mut events = page.iter().peekable();
    while let Some(event) = events.next() {
        capture_before(
            remaining,
            captured,
            event_time(event),
            ledger,
            run,
            &stream.issues,
        )?;
        let settled = match event {
            FoldEvent::Acquired(acquisition) => ledger.acquire(acquisition.clone())?,
            FoldEvent::Disposed(disposed) => {
                let fee = attached_fee(&mut events, disposed);
                map_error(stream.dispose(ledger, None, disposed, fee, &cross, run))?
            }
            FoldEvent::Moved {
                key,
                from,
                to,
                quantity,
            } => ledger.transfer(key.clone(), from.clone(), to.clone(), *quantity)?,
            FoldEvent::Departed {
                key,
                transfer,
                from,
                quantity,
            } => ledger.depart(key.clone(), transfer.clone(), from.clone(), *quantity)?,
            FoldEvent::Arrived { key, transfer, to } => {
                ledger.arrive(key.clone(), transfer.clone(), to.clone())?
            }
        };
        drop(settled);
    }
    Ok(())
}

fn capture_before(
    remaining: &mut &[Timestamp],
    output: &mut Vec<SnapshotCutoff>,
    at: Timestamp,
    ledger: &GainsLedger,
    run: &FoldRun<'_, '_>,
    issues: &[ReportIssue],
) -> Result<(), LotsError> {
    while let Some((cutoff, rest)) = remaining.split_first() {
        if *cutoff >= at {
            break;
        }
        let snap = ledger.snapshot()?;
        output.push(SnapshotCutoff {
            as_of: *cutoff,
            totals: snap.totals,
            coverage: run.coverage_through(*cutoff, issues)?,
        });
        *remaining = rest;
    }
    Ok(())
}

fn map_error<T>(result: Result<T, RealizedGainsError>) -> Result<T, LotsError> {
    result.map_err(|error| match error {
        RealizedGainsError::Fold(error) => error,
        RealizedGainsError::Rates(error) => LotsError::Rates(error),
        RealizedGainsError::Gains(error) => LotsError::Gains(error),
        RealizedGainsError::Lots(error) => LotsError::Lots(error),
        RealizedGainsError::Amount(error) => LotsError::Amount(error),
        RealizedGainsError::Policy(error) => LotsError::Policy(error),
        RealizedGainsError::Ledger(error) => LotsError::Ledger(error),
        RealizedGainsError::Inconsistent | RealizedGainsError::Csv(_) => LotsError::Storage(
            clams_storage_sqlite::api::StorageError::Corruption(error.to_string()),
        ),
    })
}
