#![doc = r" Which postings count toward a balance report: an account subtree, a connection and an asset."]

use clams_chart::ChartOfAccounts;
use clams_ledger::{AccountId, AssetId, ConnectionId, balances::BalanceKey};

#[doc = r" Restricts the postings a balance report accumulates; every absent filter keeps all postings."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PostingSelection {
    #[doc = r" Keep postings to this account or any of its descendants."]
    pub account: Option<AccountId>,
    #[doc = r" Keep postings from this connection."]
    pub connection: Option<ConnectionId>,
    #[doc = r" Keep postings in this asset."]
    pub asset: Option<AssetId>,
}

impl PostingSelection {
    #[doc = r" Creates an unfiltered posting selection keeping all postings."]
    #[must_use]
    pub const fn new() -> Self {
        Self {
            account: None,
            connection: None,
            asset: None,
        }
    }

    #[doc = r" Restricts postings to `account` and its descendants, or clears that filter when `None`."]
    #[must_use]
    pub const fn with_account(mut self, account: Option<AccountId>) -> Self {
        self.account = account;
        self
    }

    #[doc = r" Restricts postings to `connection`, or clears that filter when `None`."]
    #[must_use]
    pub const fn with_connection(mut self, connection: Option<ConnectionId>) -> Self {
        self.connection = connection;
        self
    }

    #[doc = r" Restricts postings to `asset`, or clears that filter when `None`."]
    #[must_use]
    pub const fn with_asset(mut self, asset: Option<AssetId>) -> Self {
        self.asset = asset;
        self
    }

    #[doc = r" Whether a posting with this balance key counts under `chart`'s hierarchy."]
    #[must_use]
    pub fn includes(&self, chart: &ChartOfAccounts, key: BalanceKey) -> bool {
        self.connection
            .is_none_or(|connection| connection == key.connection_id())
            && self.asset.is_none_or(|asset| asset == key.asset_id())
            && self
                .account
                .is_none_or(|root| in_subtree(chart, root, key.account_id()))
    }
}

#[doc = r" Whether `id` is `root` or one of its descendants in `chart`."]
pub(crate) fn in_subtree(chart: &ChartOfAccounts, root: AccountId, id: AccountId) -> bool {
    let mut cursor = Some(id);
    while let Some(current) = cursor {
        if current == root {
            return true;
        }
        cursor = chart.get(current).and_then(clams_chart::Account::parent_id);
    }
    false
}
