#![doc = r" Journal read API: filters, limits, report queries and summaries."]

use clams_ledger::{AccountId, AssetId, ConnectionId, JournalGroup, JournalId, Posting, Timestamp};
use serde::{Deserialize, Serialize};

use clams_journal::JournalOrigin;
use clams_ledger::{Generation, Revision};

use super::ArtifactError;
use crate::api::RootId;
use crate::api::event_metadata::{
    EventBtcFiatOverride, EventMetadata, MAX_EVENT_NOTE_BYTES, MAX_EVENT_TAG_BYTES, MAX_EVENT_TAGS,
};

mod encoding;
mod filters;
mod limits;
mod movements;
mod reports;
mod summaries;

use encoding::is_lower_hex;
pub use filters::{
    JournalExcludedFilter, JournalPageCursor, JournalPageOrder, JournalPageQuery,
    MAX_JOURNAL_ASSET_FILTERS, MAX_JOURNAL_READ_JOURNALS, MAX_JOURNAL_READ_ROWS,
};
pub use limits::{JournalEvent, JournalEventPage, JournalReadLimits};
pub use movements::{JournalMovement, JournalWindow, JournalWindowCounts};
pub use reports::{JournalBatchItem, JournalReportCursor, JournalReportPage, JournalReportQuery};
pub use summaries::{
    JournalConnectionCount, JournalConnectionKindCount, JournalCountSummary, JournalKindCount,
    JournalPostingPage, JournalPostingProjection,
};
