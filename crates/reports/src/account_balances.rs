#![doc = r" Pure sparse account hierarchy projection over exact ledger balances."]
#![doc = r""]
#![doc = r" All account kinds are retained. No rates, earnings transfer, journal"]
#![doc = r" recalculation, or missing-position inference is performed. Direct quantities,"]
#![doc = r" inclusive subtree quantities and connection alternatives are overlapping views"]
#![doc = r" and must never be summed together. Account normal side is a chart fact, not a"]
#![doc = r" restriction on the actual balance side."]

mod build;
mod errors;
mod metadata;
mod rows;
mod selection;

pub use build::build_account_balances_report;
pub use errors::{AccountBalanceArithmetic, AccountBalanceError};
pub use metadata::AccountBalanceMetadata;
pub use rows::{
    AccountAssetRow, AccountBalanceRow, AccountBalancesReport, AccountConnectionRow,
    BalanceQuantities,
};
pub use selection::PostingSelection;
pub(crate) use selection::in_subtree;

#[doc = r" Whether to include direct per-connection alternatives to consolidated totals."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionBreakdown {
    #[doc = r" Omit connection rows and do not require their display metadata."]
    Omit,
    #[doc = r" Include direct connection rows; descendant connection rollups are absent."]
    Include,
}

#[doc = r" Explicit presentation choices for a report build."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AccountBalanceOptions {
    #[doc = r" Whether to retain direct connection alternatives."]
    pub connection_breakdown: ConnectionBreakdown,
}
