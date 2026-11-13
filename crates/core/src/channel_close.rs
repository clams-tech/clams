#![doc = r" Shared audit, bounds, normalization and planning for closes spending one channel funding output."]
mod audit;
mod bounds;
mod driver;
mod outcome;
mod plan;
mod spend;
pub use audit::{CloseAudit, CloseProcessingLimits};
pub(crate) use bounds::CloseBounds;
pub(crate) use driver::{CloseHeader, CloseParties, CloseSource, prepare_close};
pub use outcome::{CloseDisposition, CloseFailure, CloseReview};
pub(crate) use plan::{ClosePreparation, plan_close};
pub(crate) use spend::{
    FundingSpend, SideFees, close_fees, funding_capacity_sats, funding_close_transaction,
    has_unknown_party, resolve_funding_spend,
};
