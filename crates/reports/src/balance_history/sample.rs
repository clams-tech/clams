#![doc = r" One balance history sample."]

use super::AccountSelection;
use crate::account_balances::{AccountBalanceRow, ConnectionBreakdown};
use clams_ledger::{
    Timestamp,
    balances::{BalanceOrigin, BalanceStatus, BalanceStreamSummary, JournalCoverage},
};

#[doc = r" Owned point-in-time rows, provisional until the producing stream finishes."]
#[doc = r""]
#[doc = r" Direct, subtree and connection quantities overlap and must not be summed."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BalanceHistorySample {
    pub(super) as_of: Timestamp,
    pub(super) origin: BalanceOrigin,
    pub(super) coverage: JournalCoverage,
    pub(super) status: BalanceStatus,
    pub(super) selection: AccountSelection,
    pub(super) connection_breakdown: ConnectionBreakdown,
    pub(super) accounts: Vec<AccountBalanceRow>,
}
impl BalanceHistorySample {
    #[doc = r" Returns the inclusive UTC cutoff."]
    #[must_use]
    pub const fn as_of(&self) -> Timestamp {
        self.as_of
    }
    #[doc = r" Returns unchanged starting-position provenance."]
    #[must_use]
    pub const fn origin(&self) -> &BalanceOrigin {
        &self.origin
    }
    #[doc = r" Returns the caller's unchanged journal coverage assertion."]
    #[must_use]
    pub const fn coverage(&self) -> JournalCoverage {
        self.coverage
    }
    #[doc = r" Returns completeness; sample finalization is a separate requirement."]
    #[must_use]
    pub const fn status(&self) -> BalanceStatus {
        self.status
    }
    #[doc = r" Returns the explicit presentation selection."]
    #[must_use]
    pub const fn selection(&self) -> AccountSelection {
        self.selection
    }
    #[doc = r" Returns whether direct wallet alternatives were requested."]
    #[must_use]
    pub const fn connection_breakdown(&self) -> ConnectionBreakdown {
        self.connection_breakdown
    }
    #[doc = r" Returns selected accounts in semantic-key order, retaining parent links."]
    #[must_use]
    pub fn accounts(&self) -> &[AccountBalanceRow] {
        &self.accounts
    }
    #[doc = r" Returns absolute closing positions only with complete basis and coverage."]
    #[doc = r""]
    #[doc = r" Even complete samples remain provisional until stream finalization."]
    #[must_use]
    pub fn closing_accounts(&self) -> Option<&[AccountBalanceRow]> {
        (self.status == BalanceStatus::Complete).then_some(self.accounts.as_slice())
    }
}

#[doc = r" Successful finalization counts; does not retain the emitted history."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BalanceHistorySummary {
    pub(super) ledger: BalanceStreamSummary,
    pub(super) total_accounts: usize,
    pub(super) total_account_asset_rows: usize,
    pub(super) total_connection_rows: usize,
}
impl BalanceHistorySummary {
    #[doc = r" Returns ledger input, key and sample counts."]
    #[must_use]
    pub const fn ledger(&self) -> &BalanceStreamSummary {
        &self.ledger
    }
    #[doc = r" Returns the total emitted account rows."]
    #[must_use]
    pub const fn total_accounts(&self) -> usize {
        self.total_accounts
    }
    #[doc = r" Returns the total emitted account/asset rows."]
    #[must_use]
    pub const fn total_account_asset_rows(&self) -> usize {
        self.total_account_asset_rows
    }
    #[doc = r" Returns the total emitted direct connection rows."]
    #[must_use]
    pub const fn total_connection_rows(&self) -> usize {
        self.total_connection_rows
    }
}
