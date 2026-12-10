#![doc = r" Statement cursors, archive summaries, rollback outcomes and event record validation."]

use crate::api::{RootId, StorageError, connection_id_serde};
use clams_journal::statement::{StatementArchive, StatementDisposition, StatementEventRecord};
use clams_ledger::{ConnectionId, Revision};
use serde::{Deserialize, Serialize};

#[doc = r" Snapshot-bound statement pagination."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct StatementCursor {
    #[doc = r" Root identity."]
    pub root_id: RootId,
    #[doc = r" Committed snapshot revision."]
    pub revision: Revision,
    #[doc = r" Exact collection filter."]
    pub query: String,
    #[doc = r" Final returned event identity."]
    pub after_id: String,
    #[doc = r" Final returned event revision."]
    pub after_revision: Revision,
}

#[doc = r" Summary of one retained statement archive file and its row and event counts."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StatementArchiveSummary {
    #[doc = r" Immutable archive identity, wallet, source, policy binding and import time."]
    pub archive: StatementArchive,
    #[doc = r" Root revision at which this archive file was imported."]
    pub revision: Revision,
    #[doc = r" Byte length of the retained original file."]
    pub byte_len: u64,
    #[doc = r" Number of parsed source rows retained for this archive."]
    pub row_count: u64,
    #[doc = r" Number of interpreted event revisions retained for this archive."]
    pub event_count: u64,
    #[doc = r" Number of current event heads pointing to this archive."]
    pub active_event_count: u64,
}

#[doc = r" Snapshot-bound keyset cursor for listing retained statement archives of one connection."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct StatementArchiveCursor {
    #[doc = r" Root identity."]
    pub root_id: RootId,
    #[doc = r" Committed snapshot revision."]
    pub revision: Revision,
    #[doc = r" Connection whose statement archives are being listed."]
    #[serde(with = "connection_id_serde")]
    pub wallet_id: ConnectionId,
    #[doc = r" Import revision of the final returned archive."]
    pub after_revision: Revision,
    #[doc = r" Archive identity of the final returned archive."]
    pub after_id: String,
}

#[doc = r" Event, metadata and transfer-link impact of deleting one statement archive."]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
pub struct StatementDeletionImpact {
    #[doc = r" Current statement events removed because no earlier archive holds them."]
    pub removed_events: u64,
    #[doc = r" Current statement events reverted to an earlier revision from another archive."]
    pub reverted_events: u64,
    #[doc = r" Saved event metadata records referencing events that would be removed."]
    pub affected_metadata_events: u64,
    #[doc = r" Saved transfer links referencing published journals of events that would be removed or reverted."]
    pub affected_transfer_links: u64,
}

#[doc = r" Result of deleting or dry-running the deletion of one statement archive."]
#[non_exhaustive]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StatementDeleteOutcome {
    #[doc = r" Whether the archive existed and was removed, or would be removed under dry run."]
    pub changed: bool,
    #[doc = r" Archive identity targeted by the deletion."]
    pub archive_id: String,
    #[doc = r" Statement source identifier when the archive existed."]
    pub source: Option<String>,
    #[doc = r" Current statement events removed because no earlier archive held them."]
    pub removed_events: u64,
    #[doc = r" Current statement events reverted to an earlier revision from another archive."]
    pub reverted_events: u64,
    #[doc = r" Root revision after deletion, or the unchanged revision when absent."]
    pub root_revision: Revision,
}

#[doc = r" Validates retained record bounds."]
#[doc = r" # Errors"]
#[doc = r" Rejects invalid IDs, revisions or excessive bytes."]
pub fn validate_event_record(record: &StatementEventRecord) -> Result<(), StorageError> {
    super::requests::event_valid(&record.event)?;
    super::requests::revision_valid(record.revision)?;
    if let StatementDisposition::Endpoint(endpoint) = &record.event.disposition {
        super::requests::derived_endpoint_valid(endpoint, record.revision)?;
    }
    super::requests::bounded(record)
}
