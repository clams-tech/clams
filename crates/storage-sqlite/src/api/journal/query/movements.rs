#![doc = r" Summed posting movements of the journals in an inclusive time window."]

use clams_ledger::{AccountId, Amount, AssetId, ConnectionId, DateTime, EntrySide, Utc};

#[doc = r" An inclusive time window over journal timestamps."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JournalWindow {
    #[doc = r" Inclusive lower bound; `None` starts at the first journal."]
    pub time_from: Option<DateTime<Utc>>,
    #[doc = r" Inclusive upper bound."]
    pub time_to: DateTime<Utc>,
}

#[doc = r" How many journals a window holds and how many of them live metadata excludes."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JournalWindowCounts {
    #[doc = r" Every journal in the window, excluded ones included."]
    pub journals: u64,
    #[doc = r" Journals in the window that live metadata excludes from reports."]
    pub excluded: u64,
}

#[doc = r" The exact sum of one side's postings to one account, asset and connection."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JournalMovement {
    #[doc = r" Effective account after live account overrides."]
    pub account_id: AccountId,
    #[doc = r" Posted asset."]
    pub asset_id: AssetId,
    #[doc = r" Posting connection."]
    pub connection_id: ConnectionId,
    #[doc = r" Debit or credit."]
    pub side: EntrySide,
    #[doc = r" Exact sum at the postings' common precision."]
    pub amount: Amount,
}
