#![doc = r" Exact proceeds allocation over existing FIFO disposal outcomes."]
#![doc = r""]
#![doc = r" This library does not select inventory or infer valuation; a fee's value as a selling"]
#![doc = r" expense is the caller's to deduct. Report projection and CSV export remain in `clams-reports`."]

mod calculation;
mod signed;
mod types;

pub use calculation::calculate_disposal;
pub(crate) use calculation::{allocate, allocate_non_realization, apply_dual_basis};
pub use signed::{ProceedsValue, SignedAmount};
pub use types::{
    DisposalGains, DisposalLeg, GainRow, GainsError, GainsLimits, GainsRange, Proceeds,
    RowSelection, RowSource, SignedGain,
};
