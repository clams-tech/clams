#![doc = "Replays the fold's lot events through the gains ledger and projects what it settles."]

use std::collections::BTreeMap;

use clams_ledger::{Amount, DateTime, Utc};
use clams_lots::realized_gains::DisposalLeg;
use clams_lots::{
    CostMethod, Disposed, EventId, EventKey, EvidenceRef, FoldEvent, GainsLedger, LedgerDisposal,
    Leg, SettledDisposal, Settlement, Valuation,
};
use clams_rates::UtcHour;
use clams_reports::{ReportIssue, ReportIssueKind};

use super::build::Stream;
use super::cross_custody::{CrossCustodyFees, attached_expense};
use super::types::{DisposalRate, RealizedGainsError, ValuedDisposal};
use super::valuation::{FeeMode, portfolio_fee_valuation, treat_fees, unreported_proceeds};
use crate::lots::LotsError;
use crate::lots::folded::FoldRun;
use crate::rates::{RateLookup, RatesError};

#[doc = r" Rate evidence of each held disposal leg until it settles; none when it was not valued."]
type Rates = BTreeMap<(EventKey, DisposalLeg), Option<DisposalRate>>;

const fn leg(leg: Leg) -> DisposalLeg {
    match leg {
        Leg::Principal => DisposalLeg::Principal,
        Leg::Fee => DisposalLeg::Fee,
    }
}

#[doc = r" The fee leg of the same payment as `disposed`, when it follows it."]
fn attached_fee<'a>(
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
    ) -> Result<Vec<(EventId, DisposalLeg)>, RealizedGainsError> {
        let mut rates = Rates::new();
        while let Some(page) = run.next_page()? {
            let cross = self.cross_custody_fees(&page, run)?;
            let mut events = page.iter().peekable();
            while let Some(event) = events.next() {
                let settled = match event {
                    FoldEvent::Acquired(acquisition) => ledger.acquire(acquisition.clone())?,
                    FoldEvent::Disposed(disposed) => {
                        let fee = attached_fee(&mut events, disposed);
                        self.dispose(&mut ledger, &mut rates, disposed, fee, &cross, run)?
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
        for disposal in ledger.finish()? {
            self.settled(disposal, &mut rates)?;
        }
        Ok(unused)
    }

    fn dispose(
        &mut self,
        ledger: &mut GainsLedger,
        rates: &mut Rates,
        disposed: &Disposed,
        fee: Option<&Disposed>,
        cross: &CrossCustodyFees,
        run: &FoldRun<'_, '_>,
    ) -> Result<Vec<SettledDisposal>, RealizedGainsError> {
        let at = disposed.outcome.disposal.recognized_at();
        let policy = self.schedule.at(disposed.outcome.disposal.key().at());
        let method = policy.method();
        if !self.range.contains(at) && !policy.costs_depend_on_proceeds() {
            return Self::unvalued(ledger, rates, disposed, fee);
        }
        let mode = if method == CostMethod::PortfolioProportional {
            FeeMode::Portfolio
        } else {
            FeeMode::SeparateLeg
        };
        if disposed.leg == Leg::Fee && mode == FeeMode::Portfolio {
            let valuation = portfolio_fee_valuation(&disposed.outcome)?;
            return Self::push_leg(ledger, rates, disposed, valuation, None, None);
        }
        let valuation = self.value(disposed, run)?;
        let fee_valuation = fee.map(|fee| self.value(fee, run)).transpose()?;
        let attached = attached_expense(
            fee_valuation.as_ref(),
            cross.shares.get(disposed.outcome.disposal.key()),
        )?;
        let treated = treat_fees(disposed.leg, mode, valuation, disposed.fiat_fee, attached)?;
        let orphan_attached =
            disposed.leg == Leg::Fee && cross.attached.contains(disposed.outcome.disposal.key());
        if self.range.contains(at)
            && !orphan_attached
            && let Some(value) = treated.fee_cost
        {
            self.fee_cost = self.fee_cost.checked_add(value)?;
        }
        let market = match method {
            CostMethod::PortfolioProportional => {
                Some(self.portfolio_market(disposed, &treated.disposal.rate)?)
            }
            CostMethod::Select(_)
            | CostMethod::SpecificIdentification { .. }
            | CostMethod::PeriodicAverage(_)
            | CostMethod::TaxOptimized { .. } => None,
        };
        let mut settled = Self::push_leg(
            ledger,
            rates,
            disposed,
            treated.disposal,
            treated.selling_expense,
            market.clone(),
        )?;
        if let Some((fee, fee_val)) = fee.zip(fee_valuation) {
            let fee_val = if mode == FeeMode::Portfolio {
                portfolio_fee_valuation(&fee.outcome)?
            } else {
                fee_val
            };
            settled.extend(Self::push_leg(ledger, rates, fee, fee_val, None, market)?);
        }
        Ok(settled)
    }

    fn push_leg(
        ledger: &mut GainsLedger,
        rates: &mut Rates,
        disposed: &Disposed,
        valuation: super::valuation::Valuation,
        selling_expense: Option<Amount>,
        market: Option<Valuation>,
    ) -> Result<Vec<SettledDisposal>, RealizedGainsError> {
        let leg = leg(disposed.leg);
        rates.insert(
            (disposed.outcome.disposal.key().clone(), leg),
            Some(valuation.rate),
        );
        Ok(ledger.dispose(LedgerDisposal {
            disposal: disposed.outcome.disposal.clone(),
            leg,
            proceeds: valuation.proceeds,
            selling_expense,
            market,
        })?)
    }

    #[doc = r" Feeds an out-of-period disposal whose proceeds no cost in the period depends on, unvalued."]
    fn unvalued(
        ledger: &mut GainsLedger,
        rates: &mut Rates,
        disposed: &Disposed,
        fee: Option<&Disposed>,
    ) -> Result<Vec<SettledDisposal>, RealizedGainsError> {
        let mut settled = Vec::new();
        for disposed in std::iter::once(disposed).chain(fee) {
            let leg = leg(disposed.leg);
            rates.insert((disposed.outcome.disposal.key().clone(), leg), None);
            settled.extend(ledger.dispose(LedgerDisposal {
                disposal: disposed.outcome.disposal.clone(),
                leg,
                proceeds: unreported_proceeds(&disposed.outcome)?,
                selling_expense: None,
                market: None,
            })?);
        }
        Ok(settled)
    }

    #[doc = r" The portfolio's market price at a disposal. While an owned account holds a digital asset"]
    #[doc = r" other than Bitcoin, the portfolio's value is unknown, because Clams values only Bitcoin:"]
    #[doc = r" the first such disposal raises a review issue on its journal, and its cost and every later"]
    #[doc = r" one stay unknown."]
    fn portfolio_market(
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
    fn market(
        &self,
        at: DateTime<Utc>,
        rate: &DisposalRate,
    ) -> Result<Valuation, RealizedGainsError> {
        if let DisposalRate::Applied { rate, .. } = rate {
            return Ok(Valuation::Price(rate.price()));
        }
        let hour = UtcHour::floor_unix_seconds(at.timestamp()).map_err(RatesError::from)?;
        let gap = match self.read.exchange_rate(&self.pair, hour)? {
            RateLookup::Found(rate) => return Ok(Valuation::Price(rate.price())),
            RateLookup::Stale { .. } => "rate-stale",
            RateLookup::Missing => "rate-missing",
        };
        Ok(Valuation::Unknown(EvidenceRef::try_new(&format!(
            "{gap}:{}:{}",
            self.pair,
            hour.unix_seconds()
        ))?))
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
        });
        Ok(())
    }
}
