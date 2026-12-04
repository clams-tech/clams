#![doc = r" Pure streaming account balance history."]
#![doc = r""]
#![doc = r" Samples are provisional until successful finalization. Selection changes the"]
#![doc = r" presented account rows, never the journal scope or completeness assertions."]

pub mod calendar;
mod csv;
mod errors;
mod projector;
mod sample;

pub use calendar::{CalendarError, CalendarInterval, SampleSchedule};
pub use csv::{BalanceHistoryCsvError, BalanceHistoryCsvNetwork, write_balance_history_csv};
pub use errors::BalanceHistoryError;
pub use projector::BalanceHistoryProjector;
pub use sample::{BalanceHistorySample, BalanceHistorySummary};

use crate::account_balances::AccountBalanceOptions;
use clams_ledger::AccountId;

#[doc = r" Account rows to present; inclusive subtree quantities retain their meaning."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountSelection {
    #[doc = r" Present all chart accounts, including empty accounts of every kind."]
    All,
    #[doc = r" Present the given account and all its descendants."]
    Subtree(AccountId),
}

#[doc = r" Explicit presentation choices."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BalanceHistoryOptions {
    #[doc = r" Account selection validated against the immutable chart at construction."]
    pub selection: AccountSelection,
    #[doc = r" Connection alternatives requested for each sample."]
    pub account_options: AccountBalanceOptions,
}

impl BalanceHistoryOptions {
    #[doc = r" Creates explicit balance-history presentation options."]
    #[must_use]
    pub const fn new(selection: AccountSelection, account_options: AccountBalanceOptions) -> Self {
        Self {
            selection,
            account_options,
        }
    }
}
