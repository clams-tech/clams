#![doc = r" The projector that builds the realized gains report."]

use super::{DisposalGains, DisposalLeg, GainsError, GainsLimits, GainsRange, GainsTotals};
use crate::{ReportCoverage, ReportStatus};
use clams_lots::{EventKey, EvidenceRef, InventoryOrigin, PoolScope, SelectionPolicy};

#[doc = r" Bounded stream over one immutable owner-wide supporting history."]
#[derive(Debug)]
pub struct GainsProjector {
    scope: PoolScope,
    policy: SelectionPolicy,
    origin: InventoryOrigin,
    range: GainsRange,
    snapshot: EvidenceRef,
    totals: GainsTotals,
    processed_disposals: u64,
    limits: GainsLimits,
    previous: Option<(EventKey, DisposalLeg)>,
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
    #[doc = r" Binds scope and origin of ALL supporting history to one snapshot; its coverage is"]
    #[doc = r" stated at [`Self::finish`], once the history has been read."]
    #[doc = r""]
    #[doc = r" Source immutability, global identity uniqueness and authentic inventory"]
    #[doc = r" outcomes are caller assertions."]
    #[doc = r" # Errors"]
    #[doc = r" Rejects an opening at/after the period start."]
    pub fn try_new(
        scope: PoolScope,
        policy: SelectionPolicy,
        origin: InventoryOrigin,
        range: GainsRange,
        snapshot: EvidenceRef,
        limits: GainsLimits,
    ) -> Result<Self, GainsError> {
        if let InventoryOrigin::Opening { through, .. } = &origin
            && range.start().is_none_or(|start| through.at() >= start)
        {
            return Err(GainsError::Range);
        }
        let totals = GainsTotals::zero(scope.basis_precision())?;
        Ok(Self {
            scope,
            policy,
            origin,
            range,
            snapshot,
            totals,
            processed_disposals: 0,
            limits,
            previous: None,
            failed: false,
        })
    }

    #[doc = r" Admits disposal costs a gains ledger already settled under a policy, in disposal order."]
    #[doc = r""]
    #[doc = r" Checks scope, order, bounds and period without recalculating the ledger's cost, and"]
    #[doc = r" returns the disposal when the presentation period selects it. Any error permanently"]
    #[doc = r" poisons this projector; replay with a new instance."]
    #[doc = r" # Errors"]
    #[doc = r" Rejects scope, order, bounds or arithmetic overflow."]
    pub fn project_settled(
        &mut self,
        gains: DisposalGains,
    ) -> Result<Option<DisposalGains>, GainsError> {
        if self.failed {
            return Err(GainsError::StreamFailed);
        }
        let result = self
            .admit(&gains)
            .and_then(|selected| self.record(selected, gains));
        if result.is_err() {
            self.failed = true;
        }
        result
    }

    #[doc = r" Checks one disposal against the stream and returns whether the period selects it."]
    fn admit(&self, gains: &DisposalGains) -> Result<bool, GainsError> {
        let leg = gains.leg();
        if *gains.scope() != self.scope {
            return Err(GainsError::Scope);
        }
        if gains.rows().len() > self.limits.rows() {
            return Err(GainsError::Limit);
        }
        if self.processed_disposals >= self.limits.disposals() {
            return Err(GainsError::Limit);
        }
        let key = gains.disposal().key();
        if self
            .previous
            .as_ref()
            .is_some_and(|(previous, previous_leg)| (previous, *previous_leg) >= (key, leg))
        {
            return Err(GainsError::Order);
        }
        if let InventoryOrigin::Opening { through, .. } = &self.origin
            && key <= through
        {
            return Err(GainsError::Order);
        }
        let selected = self.range.contains(gains.disposal().recognized_at());
        if selected {
            let rows = u64::try_from(gains.rows().len())?;
            if self
                .totals
                .selection_count()
                .checked_add(rows)
                .ok_or(GainsError::Limit)?
                > self.limits.total_rows()
            {
                return Err(GainsError::Limit);
            }
        }
        Ok(selected)
    }

    fn record(
        &mut self,
        selected: bool,
        calculated: DisposalGains,
    ) -> Result<Option<DisposalGains>, GainsError> {
        self.previous = Some((calculated.disposal().key().clone(), calculated.leg()));
        self.processed_disposals = self
            .processed_disposals
            .checked_add(1)
            .ok_or(GainsError::Limit)?;
        if !selected {
            return Ok(None);
        }
        self.totals.add(&calculated)?;
        Ok(Some(calculated))
    }

    #[doc = r" Finalizes provisional batches without retaining their rows, with the coverage of all"]
    #[doc = r" supporting history, including before the period."]
    #[doc = r" # Errors"]
    #[doc = r" Returns `StreamFailed` after any prior projection error and `Limit` when the coverage"]
    #[doc = r" has more issues than the limits allow."]
    pub fn finish(self, coverage: ReportCoverage) -> Result<GainsReport, GainsError> {
        if self.failed {
            return Err(GainsError::StreamFailed);
        }
        if coverage.issues().len() > self.limits.issues() {
            return Err(GainsError::Limit);
        }
        Ok(GainsReport {
            scope: self.scope,
            policy: self.policy,
            origin: self.origin,
            range: self.range,
            snapshot: self.snapshot,
            coverage,
            totals: self.totals,
            processed_disposals: self.processed_disposals,
        })
    }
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
