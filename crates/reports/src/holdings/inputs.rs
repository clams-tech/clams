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

#[doc = r" Which open-lot detail rows to materialize in a [`crate::holdings::HoldingsReport`]."]
#[doc = r""]
#[doc = r" Whole-pool totals, basis, allocated value and gains always reflect every open lot in the"]
#[doc = r" snapshot regardless of which detail rows are retained."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum HoldingsRowSelection {
    #[doc = r" Materialize every open-lot detail row."]
    #[default]
    All,
    #[doc = r" Compute whole-pool totals and `total_rows` without retaining individual lot rows."]
    SummaryOnly,
    #[doc = r" Retain only the half-open page `[offset, offset + limit)` of open-lot rows."]
    Page {
        #[doc = r" Zero-based index of the first open lot to retain."]
        offset: usize,
        #[doc = r" Maximum number of open-lot rows to retain."]
        limit: usize,
    },
}

impl HoldingsRowSelection {
    #[doc = r" Number of rows this selection will retain from `total_lots`."]
    #[must_use]
    pub const fn retained_count(self, total_lots: usize) -> usize {
        match self {
            Self::All => total_lots,
            Self::SummaryOnly => 0,
            Self::Page { offset, limit } => {
                let remaining = total_lots.saturating_sub(offset);
                if remaining < limit { remaining } else { limit }
            }
        }
    }

    #[doc = r" Whether the lot at zero-based `index` should be retained."]
    #[must_use]
    pub const fn includes(self, index: usize) -> bool {
        match self {
            Self::All => true,
            Self::SummaryOnly => false,
            Self::Page { offset, limit } => index >= offset && index < offset.saturating_add(limit),
        }
    }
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
    #[doc = r" Constructs positive limits for retained lot rows, custody, pending plans and issues."]
    #[doc = r" # Errors"]
    #[doc = r" Rejects any zero limit with the offending resource name."]
    pub const fn try_new(
        lots: usize,
        custody: usize,
        pending: usize,
        issues: usize,
    ) -> Result<Self, HoldingsError> {
        if lots == 0 {
            return Err(HoldingsError::ZeroLimit { resource: "lots" });
        }
        if custody == 0 {
            return Err(HoldingsError::ZeroLimit {
                resource: "custody",
            });
        }
        if pending == 0 {
            return Err(HoldingsError::ZeroLimit {
                resource: "pending",
            });
        }
        if issues == 0 {
            return Err(HoldingsError::ZeroLimit { resource: "issues" });
        }
        Ok(Self {
            lots,
            custody,
            pending,
            issues,
        })
    }

    #[doc = r" Constructs unbounded limits so large books are not rejected by arbitrary internal caps."]
    #[must_use]
    pub const fn unbounded() -> Self {
        Self {
            lots: usize::MAX,
            custody: usize::MAX,
            pending: usize::MAX,
            issues: usize::MAX,
        }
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
    #[doc = r" A configured resource limit was zero."]
    #[error("holdings {resource} limit must be greater than zero")]
    ZeroLimit {
        #[doc = r" Name of the resource whose limit was zero."]
        resource: &'static str,
    },
    #[doc = r" A configured positive bound was exceeded."]
    #[error("holdings {resource} limit exceeded: maximum {limit}, actual {actual}")]
    Limit {
        #[doc = r" Name of the bounded holdings resource (`lots`, `custody`, `pending` or `issues`)."]
        resource: &'static str,
        #[doc = r" Configured maximum for that resource."]
        limit: usize,
        #[doc = r" Observed count that exceeded the bound."]
        actual: usize,
    },
    #[doc = r" Exact monetary arithmetic failed."]
    #[error(transparent)]
    Amount(#[from] AmountError),
    #[doc = r" Validated lot remaining-basis calculation failed."]
    #[error(transparent)]
    Inventory(#[from] LotError),
}
