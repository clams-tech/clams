#![doc = "Realized gains report: folds the generation under a lot method and values each disposal."]

use clams_ledger::{Amount, JournalId};
use std::collections::BTreeSet;

use clams_lots::realized_gains::DisposalLeg;
use clams_lots::{
    Basis, CostMethod, Designation, Disposed, EvidenceRef, GainsLedger, InventoryOrigin,
    LedgerSnapshot, Leg, PolicySchedule, SelectionPolicy,
};
use clams_rates::{CurrencyPair, UtcHour};
use clams_reports::realized_gains::{GainsProjector, GainsRange};
use clams_reports::{ReportCoverage, ReportIssue};
use clams_storage_sqlite::api::cutover_allocations::CutoverAllocation;

use super::other_assets::OtherAssets;
use super::types::{
    DesignationUnused, PeriodInventorySummary, RealizedGainsError, RealizedGainsReceipt,
    RealizedGainsRequest, UnusedDesignation, ValuedDisposal,
};
use super::valuation::{Valuation, journal_proceeds, value_disposal};
use crate::lots::cutover_allocations::attach;
use crate::lots::designations::DesignatedTimes;
use crate::lots::folded::{FoldRun, snapshot};
use crate::lots::rate_cache::RateCache;
use crate::lots::{LotsError, LotsRequest, check_cancelled};
use crate::rates::RatesError;
use crate::{CancellationToken, EngineRead};

pub(super) struct Stream<'read, 'engine> {
    pub(super) read: &'read EngineRead<'engine>,
    pub(super) schedule: PolicySchedule,
    pub(super) pair: CurrencyPair,
    pub(super) cached_rates: RateCache,
    pub(super) range: GainsRange,
    pub(super) record_disposals: bool,
    pub(super) projector: GainsProjector,
    pub(super) disposals: Vec<ValuedDisposal>,
    pub(super) rate_gap_disposals: u64,
    pub(super) provisional_disposals: u64,
    pub(super) disallowed_loss: Amount,
    pub(super) fee_cost: Amount,
    #[doc = r" Opening ledger snapshot captured just before the first event at or after `range.start()`."]
    pub(super) opening_snapshot: Option<LedgerSnapshot>,
    #[doc = r" Closing ledger snapshot captured just before the first event at or after `range.end()`."]
    pub(super) closing_snapshot: Option<LedgerSnapshot>,
    #[doc = r" Bitcoin acquired inside `range`."]
    pub(super) acquired_quantity: Amount,
    #[doc = r" Cost basis acquired inside `range` (unknown if any period acquisition has unknown basis)."]
    pub(super) acquired_basis: Basis,
    #[doc = r" Digital assets other than Bitcoin, tracked only for the proportional portfolio method."]
    pub(super) other: Option<OtherAssets<'read>>,
    #[doc = r" Whether the review issue for holding another digital asset has already been emitted."]
    pub(super) other_asset_issue_raised: bool,
    #[doc = r" Review issues the replay raised, added to the fold's coverage."]
    pub(super) issues: Vec<ReportIssue>,
}

impl Stream<'_, '_> {
    pub(super) fn value(
        &mut self,
        disposed: &Disposed,
        run: &FoldRun<'_, '_>,
    ) -> Result<Valuation, RealizedGainsError> {
        let outcome = &disposed.outcome;
        let journal = JournalId::new(clams_lots::journal_evidence_id(
            outcome.disposal.evidence(),
        )?)
        .map_err(LotsError::from)?;
        if disposed.leg == Leg::Principal && run.is_unpaired(&journal) {
            return journal_proceeds(outcome, None);
        }
        if let Some(total) = disposed.proceeds {
            return journal_proceeds(outcome, Some(total));
        }
        let hour = UtcHour::floor_unix_seconds(outcome.disposal.recognized_at().timestamp())
            .map_err(RatesError::from)?;
        let read = self.read;
        let pair = &self.pair;
        let lookup = self
            .cached_rates
            .get_or_fetch(hour, |hour| read.exchange_rate(pair, hour))?;
        value_disposal(outcome, &self.pair, hour, lookup)
    }
}

impl EngineRead<'_> {
    #[doc = r" Folds the active journal generation under the requested lot method and computes realized"]
    #[doc = r" gains and losses in separate source networks, valuing each disposal in `request.fiat` at the stored"]
    #[doc = r" rate for its recognition hour."]
    #[doc = r""]
    #[doc = r" Principal proceeds use a matching manual price before recorded trade settlement,"]
    #[doc = r" shared over the selected lots pro rata by quantity. Other disposals are valued"]
    #[doc = r" from stored rates and never the network. A disposal without a usable rate keeps"]
    #[doc = r" explicitly unknown proceeds and its rows are marked, so the report is never presented as"]
    #[doc = r" complete when evidence is missing. Out-of-period dispositions are still validated."]
    #[doc = r""]
    #[doc = r" Fee bitcoin is a disposal of its own, valued at the rate for its hour. A fee attached to"]
    #[doc = r" a sale or payment is also deducted from that disposal's proceeds as a selling expense, up"]
    #[doc = r" to those proceeds. Any other known fee value is reported as `fee_cost`. Purchase fees"]
    #[doc = r" are already in the acquired lot's settled cost."]
    #[doc = r""]
    #[doc = r" Saved designations that no disposal of any reported network used are listed on every"]
    #[doc = r" receipt as unused, with the reason; they are warnings, never errors or issues."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns a missing or stale generation, storage failures, journals that do not fold,"]
    #[doc = r" rejected streams from the pure calculation, and bound or arithmetic failures."]
    pub fn realized_gains(
        &self,
        request: &RealizedGainsRequest,
        cancellation: &CancellationToken,
    ) -> Result<Vec<RealizedGainsReceipt>, RealizedGainsError> {
        check_cancelled(cancellation).map_err(RealizedGainsError::from)?;
        let networks = self
            .report_networks(request.read_limits)
            .map_err(LotsError::from)?;
        let selected = match &request.network {
            Some(network) => vec![network.clone()],
            None => networks,
        };
        let stored = self.lot_designations().map_err(LotsError::from)?;
        let designations = stored
            .iter()
            .map(crate::lots::designations::policy)
            .collect::<Result<Vec<_>, _>>()?;
        let allocations = self.cutover_allocations().map_err(LotsError::from)?;
        let designated: DesignatedTimes = designations
            .iter()
            .zip(&stored)
            .map(|(designation, saved)| {
                (
                    (designation.disposal().clone(), designation.leg()),
                    saved.designated_at,
                )
            })
            .collect();
        let mut receipts = selected
            .into_iter()
            .map(|network| {
                check_cancelled(cancellation).map_err(RealizedGainsError::from)?;
                self.realized_gains_network(
                    request,
                    network,
                    &designations,
                    &designated,
                    &allocations,
                    cancellation,
                )
            })
            .collect::<Result<Vec<_>, _>>()?;
        let unused_in = |receipt: &RealizedGainsReceipt| -> BTreeSet<(String, DisposalLeg)> {
            receipt
                .unused_designations
                .iter()
                .map(|unused| (unused.disposal_lot_id.clone(), unused.leg))
                .collect()
        };
        let mut everywhere = receipts.first().map(unused_in).unwrap_or_default();
        for receipt in receipts.iter().skip(1) {
            everywhere = &everywhere & &unused_in(receipt);
        }
        for receipt in &mut receipts {
            receipt.unused_designations.retain(|unused| {
                everywhere.contains(&(unused.disposal_lot_id.clone(), unused.leg))
            });
        }
        Ok(receipts)
    }

    #[doc = r" Folds the history in FIFO order only for its lot events, whose quantities no selection"]
    #[doc = r" order changes; the gains ledger decides every cost under the policy, so the fold never"]
    #[doc = r" spends work per open lot on a disposal."]
    fn realized_gains_network(
        &self,
        request: &RealizedGainsRequest,
        network: String,
        designations: &[Designation],
        designated: &DesignatedTimes,
        allocations: &[CutoverAllocation],
        cancellation: &CancellationToken,
    ) -> Result<RealizedGainsReceipt, RealizedGainsError> {
        let order = request.policy.first().order();
        let lots = LotsRequest::registered(
            self,
            &request.fiat,
            SelectionPolicy::Fifo,
            Some(network),
            None,
            request.read_limits,
        )?;
        let mut run = FoldRun::start(self, &lots, cancellation, Some(request.range))?;
        let (schedule, unapplied) = attach(&request.policy, allocations, |custody| {
            run.holds_custody(custody)
        })?;
        let schedule = &schedule;
        let reference = EvidenceRef::try_new(&snapshot(&run.generation, order, run.network()))
            .map_err(LotsError::from)?;
        let projector = GainsProjector::try_new(
            run.scope.clone(),
            order,
            InventoryOrigin::Inception {
                reference: reference.clone(),
            },
            request.range,
            reference,
            request.limits,
        )?;
        let other = load_other_assets(self, schedule, &lots, request.read_limits)?;
        let mut stream = Stream {
            read: self,
            schedule: schedule.clone(),
            pair: CurrencyPair::btc_to(request.fiat.clone()),
            cached_rates: RateCache::new(),
            range: request.range,
            record_disposals: true,
            projector,
            disposals: Vec::new(),
            rate_gap_disposals: 0,
            provisional_disposals: 0,
            disallowed_loss: Amount::zero(run.scope.basis_precision())?,
            fee_cost: Amount::zero(run.scope.basis_precision())?,
            opening_snapshot: None,
            closing_snapshot: None,
            acquired_quantity: Amount::from_msats(0),
            acquired_basis: Basis::Known(Amount::zero(run.scope.basis_precision())?),
            other,
            other_asset_issue_raised: false,
            issues: unapplied.issues()?,
        };
        let ledger = GainsLedger::new(
            schedule.clone(),
            run.scope.clone(),
            designations.to_vec(),
            request.limits.rows(),
        )?;
        let (unused_raw, summary): (_, PeriodInventorySummary) = stream.replay(&mut run, ledger)?;
        let unused_designations = unused(schedule, unused_raw);
        let folded = run.finish()?;
        let coverage = ReportCoverage::new(
            folded.coverage.input(),
            [folded.coverage.issues(), &stream.issues].concat(),
        );
        let report = stream.projector.finish(coverage)?;
        let status = if stream.provisional_disposals == 0 {
            report.status()
        } else {
            clams_reports::ReportStatus::Incomplete
        };
        let rows = super::provenance::rows(
            self,
            &lots,
            schedule,
            &stream.disposals,
            &folded.assets,
            &folded.provenance,
            designated,
        )?;
        Ok(RealizedGainsReceipt {
            rows,
            policy: schedule.clone(),
            provisional_disposals: stream.provisional_disposals,
            disallowed_loss: stream.disallowed_loss,
            network: folded.network,
            report,
            fiat: request.fiat.clone(),
            rate_gap_disposals: stream.rate_gap_disposals,
            fee_cost: stream.fee_cost,
            unused_designations,
            history_gaps: u64::try_from(folded.gaps.len()).unwrap_or(u64::MAX),
            status,
            generation: folded.generation,
            root_revision: folded.root_revision,
            summary,
        })
    }
}

fn load_other_assets<'read>(
    read: &'read EngineRead<'_>,
    schedule: &PolicySchedule,
    lots: &LotsRequest,
    read_limits: clams_storage_sqlite::api::journal::JournalReadLimits,
) -> Result<Option<OtherAssets<'read>>, RealizedGainsError> {
    if schedule
        .policies()
        .any(|policy| policy.method() == CostMethod::PortfolioProportional)
    {
        OtherAssets::load(read, &lots.owned_accounts, read_limits)
    } else {
        Ok(None)
    }
}

#[doc = r" The designations no disposal applied, as unused for want of a disposal when some policy is"]
#[doc = r" specific identification and otherwise because of the method."]
fn unused(
    schedule: &PolicySchedule,
    designations: Vec<(clams_lots::EventId, DisposalLeg)>,
) -> Vec<UnusedDesignation> {
    let reason = if schedule
        .policies()
        .any(|policy| matches!(policy.method(), CostMethod::SpecificIdentification { .. }))
    {
        DesignationUnused::NoDisposal
    } else {
        DesignationUnused::Method
    };
    designations
        .into_iter()
        .map(|(disposal, leg)| UnusedDesignation {
            disposal_lot_id: disposal.as_str().to_owned(),
            leg,
            reason,
        })
        .collect()
}
