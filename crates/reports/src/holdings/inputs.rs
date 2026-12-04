#![doc = r" Holdings report inputs, valuation and limits."]

use clams_ledger::{Amount, AmountError, Timestamp};
use clams_lots::{EvidenceRef, LotError, PoolScope};
use thiserror::Error;

use crate::ReportCoverage;

#[doc = r" Caller assertions about the immutable inventory and ALL supporting history."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoldingsContext {
    #[doc = r" Inclusive cutoff; all relevant events at this timestamp must be applied."]
    pub as_of: Timestamp,
    #[doc = r" Caller-retained identity of this exact immutable inventory state."]
    pub snapshot: EvidenceRef,
    #[doc = r" Supporting history from inception or opening through inclusive cutoff."]
    pub coverage: ReportCoverage,
}

#[doc = r" Explicit whole-pool value; this is neither a rate nor disposal proceeds."]
#[doc = r" Public assertions are validated against inventory and context before copying."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoldingsValuation {
    #[doc = r" Exact owner, Bitcoin asset, basis asset and precision being valued."]
    pub scope: PoolScope,
    #[doc = r" Entire remaining owner-pool quantity, including principal in transit."]
    pub quantity: Amount,
    #[doc = r" Exact inclusive report cutoff."]
    pub as_of: Timestamp,
    #[doc = r" Identity of the inventory to which this valuation applies."]
    pub snapshot: EvidenceRef,
    #[doc = r" Total value in the scope's exact basis asset and precision."]
    pub total: Amount,
    #[doc = r" Caller-retained evidence supporting the valuation assertion."]
    pub evidence: EvidenceRef,
}

#[doc = r" Inclusive output bounds checked before retaining input collections."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HoldingsLimits {
    pub(super) lots: usize,
    pub(super) custody: usize,
    pub(super) pending: usize,
    pub(super) issues: usize,
}
impl HoldingsLimits {
    #[doc = r" Constructs positive limits for open lots, custody, pending plans and issues."]
    #[doc = r" # Errors"]
    #[doc = r" Rejects any zero limit."]
    pub const fn try_new(
        lots: usize,
        custody: usize,
        pending: usize,
        issues: usize,
    ) -> Result<Self, HoldingsError> {
        if lots == 0 || custody == 0 || pending == 0 || issues == 0 {
            return Err(HoldingsError::Limit);
        }
        Ok(Self {
            lots,
            custody,
            pending,
            issues,
        })
    }
}

#[doc = r" Invalid report binding, cutoff, bounds or exact arithmetic."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum HoldingsError {
    #[doc = r" Valuation asset identities or precision differ from the pool."]
    #[error("holdings valuation scope or precision mismatch")]
    Scope,
    #[doc = r" Quantity, snapshot, timestamp or empty-pool value is inconsistent."]
    #[error("holdings valuation does not match the inventory snapshot")]
    Valuation,
    #[doc = r" Inventory includes later events or omits a known arrival due by cutoff."]
    #[error("holdings cutoff requires replay of inventory through the inclusive timestamp")]
    Cutoff,
    #[doc = r" A configured positive bound is absent or exceeded."]
    #[error("holdings resource limit exceeded or zero")]
    Limit,
    #[doc = r" Exact monetary arithmetic failed."]
    #[error(transparent)]
    Amount(#[from] AmountError),
    #[doc = r" Validated lot remaining-basis calculation failed."]
    #[error(transparent)]
    Inventory(#[from] LotError),
}
