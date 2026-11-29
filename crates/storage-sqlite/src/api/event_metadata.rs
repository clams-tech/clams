#![doc = r" Journal metadata API: annotations, change sets, encoding and records."]

use clams_ledger::{AccountId, DateTime, Decimal, JournalId, LineId, Utc};
use clams_source::EventId;
use serde::{Deserialize, Serialize};
use serialization::{
    account_id_serde, datetime_serde, decimal_serde, journal_id_serde, line_id_serde,
    optional_decimal_serde,
};

use crate::api::{MAX_INGEST_DERIVED_BYTES, MAX_PAGE_ROWS, StorageError};
use clams_ledger::{MAX_DURABLE_COUNTER, Revision};

mod annotation;
mod changes;
mod encoding;
mod query;
mod records;
mod serialization;
mod tag_edit;

pub use annotation::{EVENT_TAG_SEPARATOR, EventAnnotationTextError, EventNote, EventTag};
pub use changes::PreparedEventMetadataChangeSet;
pub use encoding::normalize_event_note_search;
use encoding::{canonical_pair, encoded_metadata_len, invalid, limit, validate_tags};
pub use query::{
    ConnectionDeletionImpact, EventMetadataCounts, EventMetadataEntry, EventMetadataField,
    EventMetadataFilter, EventMetadataStatus, PruneOrphansOutcome,
};
pub use records::{
    CustodialFeePayer, EventAccountAdjustment, EventBtcFiatOverride, EventCustody, EventMetadata,
    EventTagUse, EventTaxTreatment, MAX_EVENT_ACCOUNT_ADJUSTMENTS, MAX_EVENT_NOTE_BYTES,
    MAX_EVENT_TAG_BYTES, MAX_EVENT_TAGS, TaggedEvent,
};
pub use tag_edit::{EventTagEdit, EventTagEditCounts};
