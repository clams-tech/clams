#![doc = r" Journal entries report errors."]

use chrono::{DateTime, Utc};
use clams_ledger::{AccountId, AssetId, ConnectionId, JournalId, LineId};
use thiserror::Error;

#[doc = r" A failure to validate a report request or project selected postings."]
#[doc = r""]
#[doc = r" Errors retain the journal and line context needed to repair ambiguous input"]
#[doc = r" or incomplete metadata. Metadata errors concern selected journals only;"]
#[doc = r" metadata referenced exclusively by journals outside the requested range is"]
#[doc = r" deliberately not required."]
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ReportError {
    #[doc = r" An earlier rejected journal permanently invalidated this stream."]
    #[error("report stream was invalidated by an earlier projection error")]
    StreamFailed,
    #[doc = r" A streaming report limit was zero."]
    #[error("streaming report limits must be non-zero")]
    InvalidStreamLimit,
    #[doc = r" A timestamp/journal-ID scan was not strictly ascending."]
    #[error(
        "journal `{journal_id}` at {timestamp} is not after `{previous_journal_id}` at {previous_timestamp}"
    )]
    OutOfOrderJournal {
        #[doc = r" Timestamp of the last accepted journal."]
        previous_timestamp: DateTime<Utc>,
        #[doc = r" Identity of the last accepted journal."]
        previous_journal_id: JournalId,
        #[doc = r" Timestamp of the out-of-order journal."]
        timestamp: DateTime<Utc>,
        #[doc = r" Identity of the out-of-order journal."]
        journal_id: JournalId,
    },
    #[doc = r" A stream exceeded its total journal count limit."]
    #[error("report {resource} exceeds configured limit {limit}")]
    StreamLimitExceeded {
        #[doc = r" Name of the bounded resource."]
        resource: &'static str,
        #[doc = r" Configured inclusive resource count limit."]
        limit: u64,
    },
    #[doc = r" One whole journal exceeded the configured posting count limit."]
    #[error("journal `{journal_id}` has {actual} postings, exceeding limit {limit}")]
    JournalPostingLimitExceeded {
        #[doc = r" Oversized journal."]
        journal_id: JournalId,
        #[doc = r" Configured inclusive posting limit."]
        limit: usize,
        #[doc = r" Actual posting count."]
        actual: usize,
    },
    #[doc = r" A journal's row count does not fit the 64-bit limit domain."]
    #[error("journal `{journal_id}` row count conversion failed: {source}")]
    RowCountConversion {
        #[doc = r" Journal whose row count could not be converted."]
        journal_id: JournalId,
        #[doc = r" Failed integer conversion."]
        #[source]
        source: std::num::TryFromIntError,
    },
    #[doc = r" More than one supplied group uses the same journal identity."]
    #[error("duplicate journal `{journal_id}`")]
    DuplicateJournal {
        #[doc = r" Identity shared by multiple supplied groups."]
        journal_id: JournalId,
    },
    #[doc = r" A selected posting refers to an account absent from the metadata view."]
    #[error("journal `{journal_id}` line `{line_id}` has no metadata for account {account_id}")]
    MissingAccountMetadata {
        #[doc = r" Journal containing the posting."]
        journal_id: JournalId,
        #[doc = r" Line referring to the account."]
        line_id: LineId,
        #[doc = r" Account without metadata."]
        account_id: AccountId,
    },
    #[doc = r" A selected posting refers to an asset absent from the metadata view."]
    #[error("journal `{journal_id}` line `{line_id}` has no metadata for asset {asset_id}")]
    MissingAssetMetadata {
        #[doc = r" Journal containing the posting."]
        journal_id: JournalId,
        #[doc = r" Line referring to the asset."]
        line_id: LineId,
        #[doc = r" Asset without metadata."]
        asset_id: AssetId,
    },
    #[doc = r" A selected posting refers to a connection absent from the metadata view."]
    #[error(
        "journal `{journal_id}` line `{line_id}` has no metadata for connection {connection_id}"
    )]
    MissingConnectionMetadata {
        #[doc = r" Journal containing the posting."]
        journal_id: JournalId,
        #[doc = r" Line referring to the connection."]
        line_id: LineId,
        #[doc = r" Connection without metadata."]
        connection_id: ConnectionId,
    },
    #[doc = r" A posting's declared amount precision differs from its asset metadata."]
    #[error(
        "journal `{journal_id}` line `{line_id}` amount precision {actual} differs from asset {asset_id} precision {expected}"
    )]
    AssetPrecisionMismatch {
        #[doc = r" Journal containing the posting."]
        journal_id: JournalId,
        #[doc = r" Line with the incompatible amount precision."]
        line_id: LineId,
        #[doc = r" Asset whose metadata declares `expected` precision."]
        asset_id: AssetId,
        #[doc = r" Precision declared by the asset metadata."]
        expected: u8,
        #[doc = r" Precision carried by the posting amount."]
        actual: u8,
    },
    #[doc = r" Summing per-asset debit or credit totals overflowed."]
    #[error("asset {asset_id} journal-entry total overflowed: {source}")]
    TotalOverflow {
        #[doc = r" Asset whose debit or credit sum overflowed."]
        asset_id: AssetId,
        #[doc = r" Underlying exact-amount arithmetic error."]
        #[source]
        source: clams_ledger::AmountError,
    },
}
