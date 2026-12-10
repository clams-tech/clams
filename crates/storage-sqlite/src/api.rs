#![doc = "Bounded record, request, cursor and limit types of the persistence operations on the Clams local data root: connection configuration, sync runs and observations, jobs, journal generations and publication, catalogue state. Accounting libraries stay independent of persistence; `clams-engine` is the orchestrator."]

pub mod archive;
pub mod catalogue;
mod conflict;
pub mod connection_policy;
pub mod cutover_allocations;
mod encoding_bounds;
mod error;
pub mod event_metadata;
pub mod journal;
pub mod lot_designations;
mod quoted_text;
pub mod rates;
pub mod review;
pub mod statement;
pub mod transfer_links;
pub use conflict::{ConflictKind, ProjectionConflict};
pub use encoding_bounds::bounded;
pub use error::StorageError;
pub use quoted_text::QuotedText;

use std::{
    io::{self, Write},
    num::NonZeroU32,
};

use clams_ledger::{ConnectionId, Generation, MAX_DURABLE_COUNTER, Revision};
use clams_source::{BitcoinNetwork, ParticipantId, SourceVersion};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
pub(crate) use serialization::connection_id_serde;

mod bounded_json;
mod connections;
mod encoding;
mod integrity;
mod journal_issue;
mod pages;
mod publication;
mod root;
mod serialization;
pub mod settings;
mod source_scope;

#[doc = r" Whether a mutation commits durable state or previews changes without persisting."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum WriteMode {
    #[doc = r" Persist validated changes."]
    #[default]
    Apply,
    #[doc = r" Validate and compute outcomes without writing."]
    DryRun,
}

#[doc = r" Lifecycle visibility of catalogue or connection records."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum RecordLifecycle {
    #[doc = r" Live, non-deleted record."]
    #[default]
    Live,
    #[doc = r" Soft-deleted tombstone record."]
    Deleted,
}

pub(crate) use bounded_json::{JsonBound, bounded_json};
pub use connections::{
    ConnectionCursor, ConnectionKind, ConnectionRecord, ConnectionState, PreparedConnection,
};
pub(crate) use encoding::checked_size_u64;
use encoding::{encoded_len, validate_counter};
pub use integrity::IntegrityReport;
pub use journal_issue::{JournalIssue, JournalIssueFilter, JournalIssueKind};
pub use pages::{Page, PageLimit};
pub use publication::PublishedGeneration;
pub use root::{
    EngineKind, MAX_DURABLE_IDENTITY_BYTES, MAX_INGEST_DERIVED_BYTES, MAX_PAGE_BYTES,
    MAX_PAGE_ROWS, ROOT_FORMAT_VERSION, RootId, RootIdTag, RootInfo, TransferLinkId,
    TransferLinkIdTag, next_revision,
};
pub use settings::{
    MAX_SETTING_KEY_BYTES, MAX_SETTING_VALUE_BYTES, SETTING_VERSION, SettingRecord,
};
pub use source_scope::IngestSourceScope;
