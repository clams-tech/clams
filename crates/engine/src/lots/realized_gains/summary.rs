#![doc = "Period inventory summary tracking and portfolio market pricing during realized-gains replay."]

use clams_ledger::{Amount, Timestamp};
use clams_lots::{
    Basis, CostMethod, Disposed, EvidenceRef, FeePolicy, FoldEvent, GainsLedger, GainsPolicy,
    LedgerSnapshot, Valuation, snapshot_basis,
};
use clams_rates::UtcHour;
use clams_reports::{ReportIssue, ReportIssueKind};

use super::build::Stream;
use super::types::{DisposalRate, PeriodInventorySummary, RealizedGainsError};
use super::valuation::FeeMode;
use crate::lots::{LotsError, rate_price};
use crate::rates::{RateLookup, RatesError};

impl Stream<'_, '_> {
    pub(super) fn capture_boundaries(
        &mut self,
        at: Timestamp,
        ledger: &GainsLedger,
    ) -> Result<(), RealizedGainsError> {
        if self.opening_snapshot.is_none() && self.range.start().is_some_and(|start| at >= start) {
            self.opening_snapshot = Some(ledger.snapshot()?);
        }
        if self.closing_snapshot.is_none() && self.range.end().is_some_and(|end| at >= end) {
            self.closing_snapshot = Some(ledger.snapshot()?);
        }
        Ok(())
    }

    pub(super) fn record_period_acquisition(
        &mut self,
        at: Timestamp,
        quantity: Amount,
        basis: &Basis,
    ) -> Result<(), RealizedGainsError> {
        if self.range.contains(at) {
            self.acquired_quantity = self.acquired_quantity.checked_add(quantity)?;
            self.acquired_basis = combine_basis(&self.acquired_basis, basis)?;
        }
        Ok(())
    }

    pub(super) fn finish_summary(
        &mut self,
        final_snapshot: LedgerSnapshot,
        zero_basis: Amount,
    ) -> Result<PeriodInventorySummary, RealizedGainsError> {
        let (opening_quantity, opening_basis) = if self.range.start().is_none() {
            (Amount::from_msats(0), Basis::Known(zero_basis))
        } else {
            let snap = self
                .opening_snapshot
                .take()
                .unwrap_or_else(|| final_snapshot.clone());
            (snap.totals.quantity, snapshot_basis(&snap)?)
        };
        let closing = self.closing_snapshot.take().unwrap_or(final_snapshot);
        let closing_basis = snapshot_basis(&closing)?;
        Ok(PeriodInventorySummary {
            opening_quantity,
            opening_basis,
            acquired_quantity: self.acquired_quantity,
            acquired_basis: self.acquired_basis.clone(),
            closing_quantity: closing.totals.quantity,
            closing_basis,
        })
    }

    #[doc = r" The portfolio's market price at a disposal. While an owned account holds a digital asset"]
    #[doc = r" other than Bitcoin, the portfolio's value is unknown, because Clams values only Bitcoin:"]
    #[doc = r" the first such disposal raises a review issue on its journal, and its cost and every later"]
    #[doc = r" one stay unknown."]
    pub(super) fn portfolio_market(
        &mut self,
        disposed: &Disposed,
        rate: &DisposalRate,
    ) -> Result<Valuation, RealizedGainsError> {
        let at = disposed.outcome.disposal.recognized_at();
        let held = match self.other.as_mut() {
            Some(other) => other.held_before(at)?.map(str::to_owned),
            None => None,
        };
        let Some(code) = held else {
            return self.market(at, rate);
        };
        if !self.other_asset_issue_raised {
            self.other_asset_issue_raised = true;
            let journal = clams_lots::journal_evidence_id(disposed.outcome.disposal.evidence())?;
            self.issues.push(
                ReportIssue::try_new(
                    journal,
                    ReportIssueKind::NeedsReview,
                    &format!(
                        "{code} is held at this disposal, and the portfolio-proportional method needs the value of every digital asset held while Clams values only Bitcoin; this and every later disposal's cost is unknown, so use another method or compute form 2086 by hand"
                    ),
                )
                .map_err(LotsError::from)?,
            );
        }
        Ok(Valuation::Unknown(EvidenceRef::try_new(&format!(
            "other-digital-asset-held:{code}"
        ))?))
    }

    #[doc = r" Market price per bitcoin at a disposal, explicitly unknown without a usable rate."]
    fn market(&self, at: Timestamp, rate: &DisposalRate) -> Result<Valuation, RealizedGainsError> {
        if let DisposalRate::Applied { rate, .. } = rate {
            return Ok(Valuation::Price(rate_price(rate)?));
        }
        let hour = UtcHour::floor_unix_seconds(at.timestamp()).map_err(RatesError::from)?;
        let gap = match self.read.exchange_rate(&self.pair, hour)? {
            RateLookup::Found(rate) => return Ok(Valuation::Price(rate_price(&rate)?)),
            RateLookup::Stale { .. } => "rate-stale",
            RateLookup::Missing => "rate-missing",
        };
        Ok(Valuation::Unknown(EvidenceRef::try_new(&format!(
            "{gap}:{}:{}",
            self.pair,
            hour.unix_seconds()
        ))?))
    }
}

pub(super) fn event_time(event: &FoldEvent) -> Timestamp {
    match event {
        FoldEvent::Acquired(acquisition) => acquisition.recognized_at(),
        FoldEvent::Disposed(disposed) => disposed.outcome.disposal.recognized_at(),
        FoldEvent::Moved { key, .. }
        | FoldEvent::Departed { key, .. }
        | FoldEvent::Arrived { key, .. } => key.at(),
    }
}

fn combine_basis(left: &Basis, right: &Basis) -> Result<Basis, clams_ledger::AmountError> {
    match (left, right) {
        (Basis::Known(a), Basis::Known(b)) => Ok(Basis::Known(a.checked_add(*b)?)),
        (Basis::Unknown { reference }, _) | (_, Basis::Unknown { reference }) => {
            Ok(Basis::Unknown {
                reference: reference.clone(),
            })
        }
    }
}

pub(super) const fn fee_mode(policy: &GainsPolicy) -> FeeMode {
    if matches!(policy.method(), CostMethod::PortfolioProportional) {
        FeeMode::Portfolio
    } else if matches!(policy.fee_policy(), FeePolicy::NonCession) {
        FeeMode::NonCession
    } else {
        FeeMode::SeparateLeg
    }
}

pub(super) fn range_overlaps_day(
    range: clams_reports::realized_gains::GainsRange,
    policy: &GainsPolicy,
    at: Timestamp,
) -> bool {
    if let (Some(start), Some(end)) = (range.start(), range.end())
        && start >= end
    {
        return false;
    }
    let day = policy.day(at);
    let after_start = range.start().is_none_or(|start| day >= policy.day(start));
    let before_end = range.end().is_none_or(|end| {
        end.checked_add_nanos(-1)
            .is_some_and(|last| day <= policy.day(last))
    });
    after_start && before_end
}
