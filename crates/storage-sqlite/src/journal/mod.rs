#![doc = r" Stored journals: units, derived identity texts, issue counts, dirty sets, row decoding and keyed lookup."]

mod carried;
pub(crate) mod derived;
pub(crate) mod dirty_set;
mod postings;
mod reader;
mod source_counts;
mod unit;

pub(crate) use postings::{FRAME_LIMITS, write_postings};
pub use source_counts::IssueCounts;
pub(crate) use unit::{
    bitcoin_issue_unit, issue_unit_is_dirty, lightning_issue_key, onchain_network,
    record_unit_of_observation, unit_of_journal,
};
pub use unit::{
    lightning_partition, managed_balance_link_key, managed_balance_unit, movement_units,
    plugin_exchange_connection, plugin_exchange_unit,
};

#[doc = "Unit kind of the journal planned from one statement event; its unit key is the event identity."]
pub const UNIT_KIND_STATEMENT_EVENT: i64 = 1;
#[doc = "Unit kind of the Lightning records settled together under one correlation; its unit key is the network/asset partition followed by the correlation text."]
pub const UNIT_KIND_LIGHTNING_HASH: i64 = 2;
#[doc = "Unit kind of one Lightning record that settles alone; its unit key is the record's connection and provider identity."]
pub const UNIT_KIND_LIGHTNING_RECORD: i64 = 3;
#[doc = "Unit kind of the journal planned from one Liquid transaction; its issues are keyed by the 32 id bytes and its journals by the displayed txid."]
pub const UNIT_KIND_LIQUID_TRANSACTION: i64 = 4;
#[doc = "Unit kind of one on-chain transaction on one network; its issues are keyed `network:txid` and its journals by the displayed txid."]
pub const UNIT_KIND_BITCOIN_TX: i64 = 5;
#[doc = "Unit kind of the journals and issues of managed-balance activities; its unit key is the transfer link key"]
#[doc = "every side of a transfer shares, or else the one activity's connection and provider id."]
#[doc = "See [`managed_balance_unit`]."]
pub const UNIT_KIND_MANAGED_BALANCE: i64 = 6;
#[doc = "Issue code of a statement event that needs review."]
pub const ISSUE_CODE_STATEMENT_REVIEW: i64 = 1;
#[doc = "Issue code of a Lightning record that needs no journal."]
pub const ISSUE_CODE_LIGHTNING_SKIPPED: i64 = 2;
#[doc = "Issue code of Lightning evidence that is pending, unresolved or unsupported."]
pub const ISSUE_CODE_LIGHTNING_NEEDS_REVIEW: i64 = 3;
#[doc = "Issue code of Lightning facts that could not be built or journalized."]
pub const ISSUE_CODE_LIGHTNING_FAILED: i64 = 4;
#[doc = "Issue code of a Liquid transaction whose resolution lacks evidence."]
pub const ISSUE_CODE_LIQUID_NEEDS_EVIDENCE: i64 = 5;
#[doc = "Issue code of a Liquid transaction whose planned journal the account rules reject."]
pub const ISSUE_CODE_LIQUID_ACCOUNT_REVIEW: i64 = 7;
#[doc = "Issue code of a Liquid transaction the planner stopped on for review."]
pub const ISSUE_CODE_LIQUID_NEEDS_REVIEW: i64 = 8;
#[doc = "Issue code of on-chain evidence that needs review."]
pub const ISSUE_CODE_BITCOIN_NEEDS_REVIEW: i64 = 9;
#[doc = "Issue code of on-chain facts that could not be prepared or journalized."]
pub const ISSUE_CODE_BITCOIN_FAILED: i64 = 10;
#[doc = "Issue code of a managed-balance activity with an accounting unknown, such as an unclassified leg or an unmatched transfer."]
pub const ISSUE_CODE_MANAGED_BALANCE_REVIEW: i64 = 11;
#[doc = "Issue code of saved event metadata (stale line override or incompatible custody) that needs review."]
pub const ISSUE_CODE_METADATA_REVIEW: i64 = 12;

#[doc = "Whether `id` is the key of an issue in the issues table: a numeric issue code, a numeric unit kind, then the unit."]
#[must_use]
pub fn is_unit_issue_key(id: &str) -> bool {
    let mut fields = id.splitn(3, ':');
    let numeric = |field: Option<&str>| {
        field.is_some_and(|text| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit()))
    };
    numeric(fields.next()) && numeric(fields.next()) && fields.next().is_some()
}

pub(crate) use reader::{decode_posting, get_many_envelopes};
