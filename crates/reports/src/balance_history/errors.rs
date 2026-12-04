#![doc = r" Exact balance history projection failures."]

use crate::account_balances::AccountBalanceError;
use clams_ledger::{AccountId, balances::BalanceError};
use thiserror::Error;

#[doc = r" A failure permanently invalidates the history projector and earlier samples."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum BalanceHistoryError {
    #[doc = r" The requested subtree root is absent from the chart."]
    #[error("selected account {0} is absent from the chart")]
    MissingSelectedAccount(AccountId),
    #[doc = r" Exact ledger stream validation or arithmetic failed."]
    #[error(transparent)]
    Ledger(#[from] BalanceError),
    #[doc = r" Chart projection or display metadata validation failed."]
    #[error(transparent)]
    Accounts(#[from] AccountBalanceError),
    #[doc = r" An earlier operation failed; discard all provisional samples."]
    #[error("balance history stream previously failed")]
    StreamFailed,
}
