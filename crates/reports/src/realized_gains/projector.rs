#![doc = r" The projector that builds the realized gains report."]

use super::{
    DisposalGains, DisposalLeg, GainsError, GainsLimits, GainsRange, GainsTotals, Proceeds,
    calculate_disposal,
};
use crate::{ReportCoverage, ReportStatus};
use clams_lots::{
    Basis, DisposalOutcome, EvidenceRef, InventoryOrigin, PoolScope, SelectionPolicy,
};

#[doc = r" Bounded stream over one immutable owner-wide supporting history."]
#[derive(Debug)]
pub struct GainsProjector {
    report: GainsReport,
    limits: GainsLimits,
    previous: Option<(DisposalOutcome, DisposalLeg)>,
    failed: bool,
}

#[doc = r" Final report context and totals; rows are emitted separately as provisional batches."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GainsReport {
    scope: PoolScope,
    policy: SelectionPolicy,
    origin: InventoryOrigin,
    range: GainsRange,
    snapshot: EvidenceRef,
    coverage: ReportCoverage,
    totals: GainsTotals,
    processed_disposals: u64,
}
impl GainsProjector {
    #[doc = r" Binds scope, origin and coverage of ALL supporting history to one snapshot."]
    #[doc = r""]
    #[doc = r" Source immutability, global identity uniqueness and authentic inventory"]
    #[doc = r" outcomes are caller assertions. Coverage includes pre-period history."]
    #[doc = r" # Errors"]
    #[doc = r" Rejects coverage bounds or an opening at/after the period start."]
    pub fn try_new(
        scope: PoolScope,
        policy: SelectionPolicy,
        origin: InventoryOrigin,
        range: GainsRange,
        snapshot: EvidenceRef,
        coverage: ReportCoverage,
        limits: GainsLimits,
    ) -> Result<Self, GainsError> {
        if coverage.issues().len() > limits.issues() {
            return Err(GainsError::Limit);
        }
        if let InventoryOrigin::Opening { through, .. } = &origin
            && range.start().is_none_or(|start| through.at() >= start)
        {
            return Err(GainsError::Range);
        }
        let totals = GainsTotals::zero(scope.basis_precision())?;
        Ok(Self {
            report: GainsReport {
                scope,
                policy,
                origin,
                range,
                snapshot,
                coverage,
                totals,
                processed_disposals: 0,
            },
            limits,
            previous: None,
            failed: false,
        })
    }

    #[doc = r" Checks every disposition, including outside the presentation period."]
    #[doc = r""]
    #[doc = r" Returns an owned selected batch, provisional until successful `finish`."]
    #[doc = r" Any error permanently poisons this projector; replay with a new instance."]
    #[doc = r" # Errors"]
    #[doc = r" Rejects scope, order, bounds, malformed outcomes or arithmetic overflow."]
    pub fn project(
        &mut self,
        outcome: &DisposalOutcome,
        leg: DisposalLeg,
        proceeds: &Proceeds,
    ) -> Result<Option<DisposalGains>, GainsError> {
        if self.failed {
            return Err(GainsError::StreamFailed);
        }
        let result = self.project_inner(outcome, leg, proceeds);
        if result.is_err() {
            self.failed = true;
        }
        result
    }

    fn project_inner(
        &mut self,
        outcome: &DisposalOutcome,
        leg: DisposalLeg,
        proceeds: &Proceeds,
    ) -> Result<Option<DisposalGains>, GainsError> {
        if outcome.scope != self.report.scope {
            return Err(GainsError::Scope);
        }
        if outcome.selections.len() > self.limits.rows() {
            return Err(GainsError::Limit);
        }
        if self.report.processed_disposals >= self.limits.disposals() {
            return Err(GainsError::Limit);
        }
        let key = outcome.disposal.key();
        if self
            .previous
            .as_ref()
            .is_some_and(|(previous, previous_leg)| {
                (previous.disposal.key(), *previous_leg) >= (key, leg)
            })
        {
            return Err(GainsError::Order);
        }
        if let Some((previous, _)) = &self.previous
            && previous.disposal.key() == key
        {
            validate_pair(previous, outcome)?;
        }
        if let InventoryOrigin::Opening { through, .. } = &self.report.origin
            && key <= through
        {
            return Err(GainsError::Order);
        }
        let selected = self.report.range.contains(outcome.disposal.recognized_at());
        if selected {
            let rows = u64::try_from(outcome.selections.len())?;
            if self
                .report
                .totals
                .selection_count()
                .checked_add(rows)
                .ok_or(GainsError::Limit)?
                > self.limits.total_rows()
            {
                return Err(GainsError::Limit);
            }
        }
        let calculated = calculate_disposal(outcome, leg, proceeds, self.limits.rows())?;
        self.previous = Some((outcome.clone(), leg));
        self.report.processed_disposals = self
            .report
            .processed_disposals
            .checked_add(1)
            .ok_or(GainsError::Limit)?;
        if !selected {
            return Ok(None);
        }
        self.report.totals.add(&calculated)?;
        Ok(Some(calculated))
    }

    #[doc = r" Finalizes provisional batches without retaining their rows."]
    #[doc = r" # Errors"]
    #[doc = r" Returns `StreamFailed` after any prior projection error."]
    pub fn finish(self) -> Result<GainsReport, GainsError> {
        if self.failed {
            return Err(GainsError::StreamFailed);
        }
        Ok(self.report)
    }
}

fn validate_pair(principal: &DisposalOutcome, fee: &DisposalOutcome) -> Result<(), GainsError> {
    if principal.disposal.recognized_at() != fee.disposal.recognized_at()
        || principal.disposal.custody_id() != fee.disposal.custody_id()
        || principal.disposal.evidence() != fee.disposal.evidence()
    {
        return Err(GainsError::Outcome);
    }
    let acquisitions: std::collections::BTreeMap<_, _> = principal
        .selections
        .iter()
        .map(|selection| (selection.acquisition.key().id(), selection))
        .collect();
    for selection in &fee.selections {
        if let Some(other) = acquisitions.get(selection.acquisition.key().id()) {
            if other.acquisition != selection.acquisition {
                return Err(GainsError::Outcome);
            }
            let quantity = other.quantity.checked_add(selection.quantity)?;
            if quantity.value() > selection.acquisition.quantity().value() {
                return Err(GainsError::Outcome);
            }
            if let (Basis::Known(a), Basis::Known(b), Basis::Known(original)) = (
                &other.basis,
                &selection.basis,
                selection.acquisition.basis(),
            ) {
                let combined = a.checked_add(*b)?;
                if combined.value() > original.value()
                    || (quantity == selection.acquisition.quantity() && combined != *original)
                {
                    return Err(GainsError::Outcome);
                }
            }
        }
    }
    Ok(())
}
impl GainsReport {
    #[doc = r" Validated submitted disposition count, including excluded periods."]
    #[must_use]
    pub const fn processed_disposal_count(&self) -> u64 {
        self.processed_disposals
    }
    #[doc = r" Full economic pool and declared asset units."]
    #[must_use]
    pub const fn scope(&self) -> &PoolScope {
        &self.scope
    }
    #[doc = r" Explicit economic selection policy, never custody provenance."]
    #[must_use]
    pub const fn policy(&self) -> SelectionPolicy {
        self.policy
    }
    #[doc = r" Inception or opening assertion supporting the calculations."]
    #[must_use]
    pub const fn origin(&self) -> &InventoryOrigin {
        &self.origin
    }
    #[doc = r" Presentation period only."]
    #[must_use]
    pub const fn range(&self) -> GainsRange {
        self.range
    }
    #[doc = r" Caller-retained immutable source generation reference."]
    #[must_use]
    pub const fn snapshot(&self) -> &EvidenceRef {
        &self.snapshot
    }
    #[doc = r" Coverage and reasons for all supporting history, including before the period."]
    #[must_use]
    pub const fn coverage(&self) -> &ReportCoverage {
        &self.coverage
    }
    #[doc = r" Known subtotals and missing-value counts for the selected period."]
    #[must_use]
    pub const fn totals(&self) -> &GainsTotals {
        &self.totals
    }
    #[doc = r" Completeness never exceeds supplied historical coverage."]
    #[must_use]
    pub fn status(&self) -> ReportStatus {
        if self.totals.unvalued_quantity().value().is_zero() {
            self.coverage.status()
        } else {
            ReportStatus::Incomplete
        }
    }
}
