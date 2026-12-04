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

#[doc = r" Which direct alternatives to consolidated account totals a report carries."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionBreakdown {
    #[doc = r" Omit breakdown rows and do not require connection display metadata."]
    Omit,
    #[doc = r" One direct row per connection; descendant connection rollups are absent."]
    Connection,
    #[doc = r" One direct row per instrument (wallet, channel, account or unattributed) of each connection."]
    Instrument,
}

#[doc = r" Explicit presentation choices for a report build."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AccountBalanceOptions {
    #[doc = r" Which direct connection or instrument alternatives to retain."]
    pub connection_breakdown: ConnectionBreakdown,
}

impl AccountBalanceOptions {
    #[doc = r" Creates explicit account-balance presentation options."]
    #[must_use]
    pub const fn new(connection_breakdown: ConnectionBreakdown) -> Self {
        Self {
            connection_breakdown,
        }
    }
}
