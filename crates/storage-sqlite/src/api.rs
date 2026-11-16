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
    collections::BTreeSet,
    io::{self, Write},
    num::NonZeroU32,
};

use clams_ledger::{ConnectionId, Generation, MAX_DURABLE_COUNTER, Revision, Uuid};
use clams_source::{BitcoinNetwork, ParticipantId, SourceVersion};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use serialization::connection_id_serde;
pub(crate) use serialization::uuid_serde;

mod bounded_json;
mod connections;
mod encoding;
mod integrity;
mod journal_issue;
mod metadata;
mod metadata_cursor;
mod pages;
mod publication;
mod root;
mod serialization;
mod source_scope;

pub(crate) use bounded_json::{JsonBound, bounded_json};
pub use connections::{
    ConnectionCursor, ConnectionKind, ConnectionRecord, ConnectionState, PreparedConnection,
};
pub(crate) use encoding::checked_size_u64;
use encoding::{collect_unique, encoded_len, validate_counter};
pub use integrity::IntegrityReport;
pub use journal_issue::{JournalIssue, JournalIssueFilter, JournalIssueKind};
pub use metadata::{MetadataChangeSet, MetadataRecord};
pub use metadata_cursor::MetadataCursor;
pub use pages::{Page, PageLimit};
pub use publication::PublishedGeneration;
pub use root::{
    EngineKind, MAX_DURABLE_IDENTITY_BYTES, MAX_INGEST_DERIVED_BYTES, MAX_PAGE_BYTES,
    MAX_PAGE_ROWS, ROOT_FORMAT_VERSION, RootInfo, next_revision,
};
pub use source_scope::IngestSourceScope;
