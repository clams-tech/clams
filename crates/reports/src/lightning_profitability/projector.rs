#![doc = r" The projector that builds the Lightning profitability report."]

use super::{OperatingResult, ProfitComponent, ProfitError, ProfitEvent, ProfitKind, ProfitPeriod};
use crate::{ReportCoverage, ReportStatus};
use clams_ledger::Amount;

#[doc = r" Selected exact quantities. Unknown candidate costs never become zero costs."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfitTotals {
    #[doc = r" External forwarding income."]
    pub routing_income: Amount,
    #[doc = r" Explicit liquidity operating fees."]
    pub liquidity_cost: Amount,
    #[doc = r" Explicit lifecycle mining operating fees."]
    pub lifecycle_mining_cost: Amount,
    #[doc = r" Ordinary payment fees excluded from operating result."]
    pub ordinary_payment_fee: Amount,
    #[doc = r" Known candidate quantities awaiting attribution, excluded from subtotal."]
    pub unresolved_candidate: Amount,
    #[doc = "Known lifecycle fee candidates paid on another connection."]
    pub unattributed_lifecycle_cost: Amount,
    #[doc = r" Explicit costs excluded by operating policy."]
    pub out_of_scope_cost: Amount,
    #[doc = r" Number of unresolved components, including unknown quantities."]
    pub unresolved_components: usize,
}
impl ProfitTotals {
    fn zero() -> Self {
        let zero = Amount::from_msats(0);
        Self {
            routing_income: zero,
            liquidity_cost: zero,
            lifecycle_mining_cost: zero,
            ordinary_payment_fee: zero,
            unresolved_candidate: zero,
            unattributed_lifecycle_cost: zero,
            out_of_scope_cost: zero,
            unresolved_components: 0,
        }
    }
    #[doc = r" Income less explicit liquidity and lifecycle costs, excluding unresolved costs."]
    #[doc = r" # Errors"]
    #[doc = r" Returns an error if exact cost addition exceeds the amount representation."]
    pub fn known_subtotal(&self) -> Result<OperatingResult, ProfitError> {
        let costs = self
            .liquidity_cost
            .checked_add(self.lifecycle_mining_cost)?;
        if self.routing_income.value() >= costs.value() {
            Ok(OperatingResult::Surplus(
                self.routing_income.checked_sub(costs)?,
            ))
        } else {
            Ok(OperatingResult::Deficit(
                costs.checked_sub(self.routing_income)?,
            ))
        }
    }
    fn add(&mut self, event: &ProfitEvent) -> Result<(), ProfitError> {
        for c in &event.components {
            self.add_component(c)?;
        }
        Ok(())
    }

    fn add_component(&mut self, component: &ProfitComponent) -> Result<(), ProfitError> {
        if component.kind == ProfitKind::Unresolved {
            self.unresolved_components = count(self.unresolved_components, 1)?;
        }
        self.add_amount(component.kind, component.amount)?;
        Ok(())
    }

    fn add_amount(&mut self, kind: ProfitKind, amount: Amount) -> Result<(), ProfitError> {
        let target = match kind {
            ProfitKind::RoutingIncome => &mut self.routing_income,
            ProfitKind::LiquidityCost => &mut self.liquidity_cost,
            ProfitKind::LifecycleMiningCost => &mut self.lifecycle_mining_cost,
            ProfitKind::OrdinaryPaymentFee => &mut self.ordinary_payment_fee,
            ProfitKind::Unresolved => &mut self.unresolved_candidate,
            ProfitKind::UnattributedLifecycleCost => &mut self.unattributed_lifecycle_cost,
            ProfitKind::NoProfit => return Ok(()),
            ProfitKind::OutOfScopeCost => &mut self.out_of_scope_cost,
        };
        *target = target.checked_add(amount)?;
        Ok(())
    }
}
#[doc = "Selected operating totals and their source coverage."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfitReport {
    period: ProfitPeriod,
    coverage: ReportCoverage,
    totals: ProfitTotals,
    known_subtotal: OperatingResult,
}
impl ProfitReport {
    #[doc = "Requested half-open period."]
    #[must_use]
    pub const fn period(&self) -> ProfitPeriod {
        self.period
    }
    #[doc = "Source coverage supplied by the caller."]
    #[must_use]
    pub const fn coverage(&self) -> &ReportCoverage {
        &self.coverage
    }
    #[doc = "Selected exact quantities and event counts."]
    #[must_use]
    pub const fn totals(&self) -> &ProfitTotals {
        &self.totals
    }
    #[doc = "Income less attributed operating costs, excluding unattributed candidates."]
    #[must_use]
    pub const fn known_subtotal(&self) -> OperatingResult {
        self.known_subtotal
    }
    #[doc = "Known node net when source coverage and included cost quantities are complete."]
    #[must_use]
    pub fn complete_net(&self) -> Option<OperatingResult> {
        (self.coverage.status() == ReportStatus::Complete && self.totals.unresolved_components == 0)
            .then_some(self.known_subtotal)
    }
    #[doc = "Coverage with unresolved amounts and unattributed lifecycle candidates retained."]
    #[must_use]
    pub fn status(&self) -> ReportStatus {
        if self.totals.unresolved_components > 0
            || !self.totals.unattributed_lifecycle_cost.value().is_zero()
        {
            ReportStatus::Incomplete
        } else {
            self.coverage.status()
        }
    }
}
#[doc = "Accumulates classified operating amounts within one half-open period."]
#[derive(Debug, Clone)]
pub struct ProfitProjector {
    period: ProfitPeriod,
    coverage: ReportCoverage,
    totals: ProfitTotals,
}
impl ProfitProjector {
    #[doc = "Starts an empty operating result for the selected period and coverage."]
    #[must_use]
    pub fn new(period: ProfitPeriod, coverage: ReportCoverage) -> Self {
        Self {
            period,
            coverage,
            totals: ProfitTotals::zero(),
        }
    }
    #[doc = "Requested interval used by channel attribution."]
    #[must_use]
    pub const fn period(&self) -> ProfitPeriod {
        self.period
    }
    #[doc = "Adds components whose timestamp is in the selected period."]
    #[doc = "# Errors"]
    #[doc = "Returns exact arithmetic or event-count overflow."]
    pub fn push(&mut self, event: &ProfitEvent) -> Result<(), ProfitError> {
        if event.timestamp >= self.period.start && event.timestamp < self.period.end {
            self.totals.add(event)?;
        }
        Ok(())
    }
    #[doc = "Retains known totals while marking missing attribution."]
    pub fn mark_partial(&mut self) {
        self.coverage.mark_partial();
    }
    #[doc = "Returns selected operating totals and their known subtotal."]
    #[doc = "# Errors"]
    #[doc = "Returns exact subtotal overflow."]
    pub fn finish(self) -> Result<ProfitReport, ProfitError> {
        Ok(ProfitReport {
            period: self.period,
            coverage: self.coverage,
            known_subtotal: self.totals.known_subtotal()?,
            totals: self.totals,
        })
    }
}
fn count(value: usize, add: usize) -> Result<usize, ProfitError> {
    value.checked_add(add).ok_or(ProfitError::Overflow)
}
