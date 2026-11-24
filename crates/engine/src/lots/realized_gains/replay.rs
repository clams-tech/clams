#![doc = "Replays the fold's lot events through the gains ledger and projects what it settles."]

use std::collections::BTreeMap;

use clams_ledger::Amount;
use clams_lots::realized_gains::DisposalLeg;
use clams_lots::{
    CostMethod, DisposalTreatment, Disposed, EventId, EventKey, FeePolicy, FoldEvent, GainsLedger,
    GainsPolicy, LedgerDisposal, Leg, SettledDisposal, Settlement, Valuation,
};
use clams_reports::{ReportIssue, ReportIssueKind};

use super::build::Stream;
use super::cross_custody::{CrossCustodyFees, attached_expense};
use super::summary::event_time;
use super::types::{DisposalRate, PeriodInventorySummary, RealizedGainsError, ValuedDisposal};
use super::valuation::{
    FeeMode, non_cession_fee_valuation, non_realization_valuation, treat_fees, unreported_proceeds,
    write_off_valuation,
};
use crate::lots::LotsError;
use crate::lots::folded::FoldRun;

#[doc = r" Rate evidence of each held disposal leg until it settles; none when it was not valued."]
pub(super) type Rates = BTreeMap<(EventKey, DisposalLeg), Option<DisposalRate>>;

const fn leg(leg: Leg) -> DisposalLeg {
    match leg {
        Leg::Principal => DisposalLeg::Principal,
        Leg::Fee => DisposalLeg::Fee,
    }
}

#[doc = r" The fee leg of the same payment as `disposed`, when it follows it."]
pub(super) fn attached_fee<'a>(
    events: &mut std::iter::Peekable<std::slice::Iter<'a, FoldEvent>>,
    disposed: &Disposed,
) -> Option<&'a Disposed> {
    if let Some(FoldEvent::Disposed(fee)) = events.peek().copied()
        && disposed.leg == Leg::Principal
        && fee.leg == Leg::Fee
        && fee.outcome.disposal.key() == disposed.outcome.disposal.key()
    {
        events.next();
        return Some(fee);
    }
    None
}

impl Stream<'_, '_> {
    #[doc = r" Feeds each folded page to the ledger and projects every disposal as it settles, so only"]
    #[doc = r" one page, the ledger's open windows and the period's rows are held at once. Returns the"]
    #[doc = r" designations the ledger never applied; a custody allocation a cutover could not honor is"]
    #[doc = r" a review issue."]
    #[doc = r" A disposal outside the period is valued only when the policy in force at it makes later"]
    #[doc = r" costs depend on its proceeds: loss deferral, the portfolio method or tax-optimized selection."]
    pub(super) fn replay(
        &mut self,
        run: &mut FoldRun<'_, '_>,
        mut ledger: GainsLedger,
    ) -> Result<(Vec<(EventId, DisposalLeg)>, PeriodInventorySummary), RealizedGainsError> {
        let mut rates = Rates::new();
        while let Some(page) = run.next_page()? {
            let cross = self.cross_custody_fees(&page, run)?;
            let mut events = page.iter().peekable();
            while let Some(event) = events.next() {
                self.capture_boundaries(event_time(event), &ledger)?;
                let settled = match event {
                    FoldEvent::Acquired(acquisition) => {
                        self.record_period_acquisition(
                            acquisition.recognized_at(),
                            acquisition.quantity(),
                            acquisition.basis(),
                        )?;
                        ledger.acquire(acquisition.clone())?
                    }
                    FoldEvent::Disposed(disposed) => {
                        let fee = attached_fee(&mut events, disposed);
                        self.dispose(&mut ledger, Some(&mut rates), disposed, fee, &cross, run)?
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
                for disposal in settled {
                    self.settled(disposal, &mut rates)?;
                }
            }
        }
        let unused = ledger.unused_designations();
        for issue in ledger.cutover_issues() {
            self.issues.push(
                ReportIssue::try_new(
                    &format!("gains-policy-cutover:{}", issue.at.to_rfc3339()),
                    ReportIssueKind::NeedsReview,
                    &issue.problem.to_string(),
                )
                .map_err(LotsError::from)?,
            );
        }
        let (tail, final_snapshot) = ledger.finish_with_snapshot()?;
        for disposal in tail {
            self.settled(disposal, &mut rates)?;
        }
        let summary =
            self.finish_summary(final_snapshot, Amount::zero(run.scope.basis_precision())?)?;
        Ok((unused, summary))
    }

    pub(super) fn dispose(
        &mut self,
        ledger: &mut GainsLedger,
        mut rates: Option<&mut Rates>,
        disposed: &Disposed,
        fee: Option<&Disposed>,
        cross: &CrossCustodyFees,
        run: &FoldRun<'_, '_>,
    ) -> Result<Vec<SettledDisposal>, RealizedGainsError> {
        let at = disposed.outcome.disposal.recognized_at();
        let policy = self.schedule.at(disposed.outcome.disposal.key().at());
        let method = policy.method();
        let mode = fee_mode(policy);
        let needs_valuation = self.needs_valuation(policy, at);
        if !needs_valuation {
            return Self::unvalued(ledger, rates, disposed, fee);
        }
        if disposed.leg == Leg::Fee && mode != FeeMode::SeparateLeg {
            let valuation = non_cession_fee_valuation(&disposed.outcome)?;
            return Self::push_leg(ledger, rates, disposed, valuation, None, None);
        }
        if disposed.treatment != DisposalTreatment::Taxable {
            return self.dispose_special(ledger, rates, disposed, fee, mode, run);
        }
        let valuation = self.value(disposed, run)?;
        let fee_valuation = self.value_attached_fee(fee, mode, run)?;
        let cross_share = (mode != FeeMode::NonCession)
            .then(|| cross.shares.get(disposed.outcome.disposal.key()))
            .flatten();
        let attached = attached_expense(fee_valuation.as_ref(), cross_share)?;
        let treated = treat_fees(disposed.leg, mode, valuation, disposed.fiat_fee, attached)?;
        self.record_lone_fee(at, disposed, cross, treated.fee_cost)?;
        let market = self.disposal_market(method, disposed, &treated.disposal.rate)?;
        let mut settled = Self::push_leg(
            ledger,
            rates.as_deref_mut(),
            disposed,
            treated.disposal,
            treated.selling_expense,
            market.clone(),
        )?;
        if let Some(fee) = fee {
            let fee_val = self.attached_fee_valuation(fee, mode, fee_valuation, run)?;
            settled.extend(Self::push_leg(ledger, rates, fee, fee_val, None, market)?);
        }
        Ok(settled)
    }

    fn needs_valuation(
        &self,
        policy: &GainsPolicy,
        at: clams_ledger::DateTime<clams_ledger::Utc>,
    ) -> bool {
        if policy.costs_depend_on_proceeds() {
            return true;
        }
        if !self.record_disposals {
            return false;
        }
        self.range.contains(at)
            || (policy.pools_same_day_proceeds() && range_overlaps_day(self.range, policy, at))
    }

    fn value_attached_fee(
        &mut self,
        fee: Option<&Disposed>,
        mode: FeeMode,
        run: &FoldRun<'_, '_>,
    ) -> Result<Option<super::valuation::Valuation>, RealizedGainsError> {
        match (fee, mode) {
            (Some(fee), FeeMode::SeparateLeg | FeeMode::Portfolio) => {
                Ok(Some(self.value(fee, run)?))
            }
            (Some(_) | None, FeeMode::NonCession)
            | (None, FeeMode::SeparateLeg | FeeMode::Portfolio) => Ok(None),
        }
    }

    fn attached_fee_valuation(
        &mut self,
        fee: &Disposed,
        mode: FeeMode,
        prevalued: Option<super::valuation::Valuation>,
        run: &FoldRun<'_, '_>,
    ) -> Result<super::valuation::Valuation, RealizedGainsError> {
        match (mode, prevalued) {
            (FeeMode::SeparateLeg, Some(val)) => Ok(val),
            (FeeMode::SeparateLeg, None) => self.value(fee, run),
            (FeeMode::Portfolio | FeeMode::NonCession, _) => {
                non_cession_fee_valuation(&fee.outcome)
            }
        }
    }

    fn record_lone_fee(
        &mut self,
        at: clams_ledger::DateTime<clams_ledger::Utc>,
        disposed: &Disposed,
        cross: &CrossCustodyFees,
        fee_cost: Option<Amount>,
    ) -> Result<(), RealizedGainsError> {
        let orphan_attached =
            disposed.leg == Leg::Fee && cross.attached.contains(disposed.outcome.disposal.key());
        if self.range.contains(at)
            && !orphan_attached
            && let Some(value) = fee_cost
        {
            self.fee_cost = self.fee_cost.checked_add(value)?;
        }
        Ok(())
    }

    fn disposal_market(
        &mut self,
        method: CostMethod,
        disposed: &Disposed,
        rate: &DisposalRate,
    ) -> Result<Option<Valuation>, RealizedGainsError> {
        match method {
            CostMethod::PortfolioProportional => Ok(Some(self.portfolio_market(disposed, rate)?)),
            CostMethod::Select(_)
            | CostMethod::SpecificIdentification { .. }
            | CostMethod::PeriodicAverage(_)
            | CostMethod::TaxOptimized { .. } => Ok(None),
        }
    }

    fn dispose_special(
        &mut self,
        ledger: &mut GainsLedger,
        mut rates: Option<&mut Rates>,
        disposed: &Disposed,
        fee: Option<&Disposed>,
        mode: FeeMode,
        run: &FoldRun<'_, '_>,
    ) -> Result<Vec<SettledDisposal>, RealizedGainsError> {
        let valuation = match disposed.treatment {
            DisposalTreatment::NonRealization => non_realization_valuation(&disposed.outcome)?,
            DisposalTreatment::WriteOff => write_off_valuation(&disposed.outcome)?,
            DisposalTreatment::Taxable => return Err(RealizedGainsError::Inconsistent),
        };
        let mut settled = Self::push_leg(
            ledger,
            rates.as_deref_mut(),
            disposed,
            valuation,
            None,
            None,
        )?;
        if let Some(fee) = fee {
            let fee_val = if mode == FeeMode::SeparateLeg {
                self.value(fee, run)?
            } else {
                non_cession_fee_valuation(&fee.outcome)?
            };
            settled.extend(Self::push_leg(ledger, rates, fee, fee_val, None, None)?);
        }
        Ok(settled)
    }

    fn push_leg(
        ledger: &mut GainsLedger,
        rates: Option<&mut Rates>,
        disposed: &Disposed,
        valuation: super::valuation::Valuation,
        selling_expense: Option<Amount>,
        market: Option<Valuation>,
    ) -> Result<Vec<SettledDisposal>, RealizedGainsError> {
        let leg = leg(disposed.leg);
        if let Some(rates) = rates {
            rates.insert(
                (disposed.outcome.disposal.key().clone(), leg),
                Some(valuation.rate),
            );
        }
        Ok(ledger.dispose(LedgerDisposal {
            disposal: disposed.outcome.disposal.clone(),
            leg,
            proceeds: valuation.proceeds,
            selling_expense,
            market,
            treatment: disposed.treatment,
        })?)
    }

    #[doc = r" Feeds an out-of-period disposal whose proceeds no cost in the period depends on, unvalued."]
    fn unvalued(
        ledger: &mut GainsLedger,
        mut rates: Option<&mut Rates>,
        disposed: &Disposed,
        fee: Option<&Disposed>,
    ) -> Result<Vec<SettledDisposal>, RealizedGainsError> {
        let mut settled = Vec::new();
        for disposed in std::iter::once(disposed).chain(fee) {
            let leg = leg(disposed.leg);
            if let Some(rates) = rates.as_deref_mut() {
                rates.insert((disposed.outcome.disposal.key().clone(), leg), None);
            }
            settled.extend(ledger.dispose(LedgerDisposal {
                disposal: disposed.outcome.disposal.clone(),
                leg,
                proceeds: unreported_proceeds(&disposed.outcome)?,
                selling_expense: None,
                market: None,
                treatment: disposed.treatment,
            })?);
        }
        Ok(settled)
    }

    fn settled(
        &mut self,
        disposal: SettledDisposal,
        rates: &mut Rates,
    ) -> Result<(), RealizedGainsError> {
        let key = (
            disposal.gains.disposal().key().clone(),
            disposal.gains.leg(),
        );
        let rate = rates.remove(&key).ok_or(RealizedGainsError::Inconsistent)?;
        let Some(gains) = self.projector.project_settled(disposal.gains)? else {
            return Ok(());
        };
        let rate = rate.ok_or(RealizedGainsError::Inconsistent)?;
        if matches!(
            rate,
            DisposalRate::Stale { .. } | DisposalRate::Missing { .. }
        ) {
            self.rate_gap_disposals = self.rate_gap_disposals.saturating_add(1);
        }
        if disposal.settlement == Settlement::Provisional {
            self.provisional_disposals = self.provisional_disposals.saturating_add(1);
        }
        for terms in &disposal.rows {
            if let Some(amount) = terms.disallowed_loss {
                self.disallowed_loss = self.disallowed_loss.checked_add(amount)?;
            }
        }
        self.disposals.push(ValuedDisposal {
            gains,
            rate,
            settlement: disposal.settlement,
            terms: disposal.rows,
            selling_expense: disposal.selling_expense,
            treatment: disposal.treatment,
        });
        Ok(())
    }
}

const fn fee_mode(policy: &GainsPolicy) -> FeeMode {
    if matches!(policy.method(), CostMethod::PortfolioProportional) {
        FeeMode::Portfolio
    } else if matches!(policy.fee_policy(), FeePolicy::NonCession) {
        FeeMode::NonCession
    } else {
        FeeMode::SeparateLeg
    }
}

fn range_overlaps_day(
    range: clams_reports::realized_gains::GainsRange,
    policy: &GainsPolicy,
    at: clams_ledger::DateTime<clams_ledger::Utc>,
) -> bool {
    if let (Some(start), Some(end)) = (range.start(), range.end())
        && start >= end
    {
        return false;
    }
    let day = policy.day(at);
    let after_start = range.start().is_none_or(|start| day >= policy.day(start));
    let before_end = range.end().is_none_or(|end| {
        end.checked_sub_signed(chrono::TimeDelta::nanoseconds(1))
            .is_some_and(|last| day <= policy.day(last))
    });
    after_start && before_end
}
