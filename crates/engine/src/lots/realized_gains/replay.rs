#![doc = "Replays the fold's lot events through the gains ledger and projects what it settles."]

use std::collections::BTreeMap;

use clams_ledger::{DateTime, Utc};
use clams_lots::realized_gains::DisposalLeg;
use clams_lots::{
    CostMethod, Disposed, EventId, EventKey, EvidenceRef, FoldEvent, GainsLedger, LedgerDisposal,
    Leg, SettledDisposal, Settlement, Valuation,
};
use clams_rates::UtcHour;
use clams_reports::{ReportIssue, ReportIssueKind};

use super::build::Stream;
use super::types::{DisposalRate, RealizedGainsError, ValuedDisposal};
use super::valuation::{treat_fees, unreported_proceeds};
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
            let mut events = page.iter().peekable();
            while let Some(event) = events.next() {
                let settled = match event {
                    FoldEvent::Acquired(acquisition) => ledger.acquire(acquisition.clone())?,
                    FoldEvent::Disposed(disposed) => {
                        let fee = attached_fee(&mut events, disposed);
                        self.dispose(&mut ledger, &mut rates, disposed, fee, run)?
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
        run: &FoldRun<'_, '_>,
    ) -> Result<Vec<SettledDisposal>, RealizedGainsError> {
        let at = disposed.outcome.disposal.recognized_at();
        let policy = self.schedule.at(disposed.outcome.disposal.key().at());
        let method = policy.method();
        if !self.range.contains(at) && !policy.costs_depend_on_proceeds() {
            return Self::unvalued(ledger, rates, disposed, fee);
        }
        let valuation = self.value(disposed, run)?;
        let fee_valuation = fee.map(|fee| self.value(fee, run)).transpose()?;
        let treated = treat_fees(disposed.leg, valuation, fee_valuation)?;
        if self.range.contains(at)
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
        let expense = treated
            .fee
            .as_ref()
            .and_then(|fee| fee.proceeds.value().known())
            .map(clams_lots::realized_gains::SignedAmount::magnitude);
        let mut settled = Vec::new();
        let legs = [
            Some((disposed, treated.disposal, expense)),
            fee.zip(treated.fee)
                .map(|(fee, valuation)| (fee, valuation, None)),
        ];
        for (disposed, valuation, selling_expense) in legs.into_iter().flatten() {
            let leg = leg(disposed.leg);
            rates.insert(
                (disposed.outcome.disposal.key().clone(), leg),
                Some(valuation.rate),
            );
            settled.extend(ledger.dispose(LedgerDisposal {
                disposal: disposed.outcome.disposal.clone(),
                leg,
                proceeds: valuation.proceeds,
                selling_expense,
                market: market.clone(),
            })?);
        }
        Ok(settled)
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
        self.other = None;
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
