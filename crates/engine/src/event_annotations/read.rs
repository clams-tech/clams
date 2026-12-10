#![doc = "Reads live event metadata pages, single-event detail, counts and deletion impact."]

use std::collections::BTreeMap;

use clams_ledger::ConnectionId;
use clams_source::EventId;
use clams_storage_sqlite::api::event_metadata::{
    ConnectionDeletionImpact, EventMetadata, EventMetadataCounts, EventMetadataEntry,
    EventMetadataFilter, EventTag, EventTagUse, TaggedEvent,
};
use clams_storage_sqlite::api::{Page, PageLimit, StorageError};

use crate::EngineRead;

impl EngineRead<'_> {
    #[doc = "Pages saved non-empty event metadata matching `filter` in event-ID order."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns page-limit, stored-identity or SQLite errors."]
    pub fn event_metadata_entries(
        &self,
        filter: &EventMetadataFilter,
        after: Option<&EventId>,
        limit: PageLimit,
    ) -> Result<Page<EventMetadataEntry, EventId>, StorageError> {
        self.view()
            .event_metadata_entries_page(filter, after, limit)
    }

    #[doc = "Reads one event's saved metadata, attachment status and published journal IDs."]
    #[doc = "Returns `None` when the event has neither saved metadata nor retained evidence."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns stored-identity or SQLite errors."]
    pub fn event_metadata_entry(
        &self,
        event_id: &EventId,
    ) -> Result<Option<EventMetadataEntry>, StorageError> {
        self.view().event_metadata_entry(event_id)
    }

    #[doc = "Counts saved non-empty event metadata records split into attached and orphaned."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns SQLite read errors."]
    pub fn event_metadata_counts(&self) -> Result<EventMetadataCounts, StorageError> {
        self.view().event_metadata_counts()
    }

    #[doc = "Counts user-authored metadata, policies and transfer links linked to one connection."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns SQLite read errors."]
    pub fn connection_deletion_impact(
        &self,
        connection_id: ConnectionId,
    ) -> Result<ConnectionDeletionImpact, StorageError> {
        self.view().connection_deletion_impact(connection_id)
    }

    #[doc = "Pages tagged source-event memberships with retained status and the latest published journal IDs."]
    #[doc = "Review events and stored orphans remain visible without requiring fresh journals. Pages count whole events and retain every associated journal ID."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns page-limit, stored identity, encoding or backend failures."]
    pub fn tagged_events(
        &self,
        tag: &EventTag,
        after: Option<&EventId>,
        limit: PageLimit,
    ) -> Result<Page<TaggedEvent, EventId>, StorageError> {
        self.view().tagged_event_page(tag, after, limit)
    }

    #[doc = r" Reads live metadata for events in request order, preserving duplicates."]
    #[doc = r""]
    #[doc = r" An event without a stored record yields `EventMetadata::empty`, whose revision"]
    #[doc = r" is zero until its first edit. The records are keyed by event"]
    #[doc = r" identity and are returned whether or not the event currently produces a journal."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns batch limit, stored-data decoding, or backend errors."]
    pub fn event_annotations(&self, ids: &[EventId]) -> Result<Vec<EventMetadata>, StorageError> {
        self.view()
            .event_metadata_batch(ids, PageLimit::default())?
            .into_iter()
            .zip(ids)
            .map(|(record, id)| Ok(record.unwrap_or_else(|| EventMetadata::empty(id.clone()))))
            .collect()
    }

    #[doc = r" Pages the distinct tags in use, in tag order, with total and orphaned counts."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns backend or stored-data errors."]
    pub fn event_tags(
        &self,
        after: Option<&str>,
        limit: PageLimit,
    ) -> Result<Page<EventTagUse, String>, StorageError> {
        self.view().event_tag_page(after, limit)
    }

    #[doc = "Returns the sorted deduplicated retained event IDs matching an on-chain Bitcoin or Liquid transaction ID, optionally restricted to one connection."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns stored-identity or SQLite read errors."]
    pub fn onchain_txid_event_ids(
        &self,
        txid_hex: &str,
        connection: Option<ConnectionId>,
    ) -> Result<Vec<EventId>, StorageError> {
        self.view().onchain_txid_event_ids(txid_hex, connection)
    }

    #[doc = "Returns sorted deduplicated retained event IDs keyed by normalized lowercase 64-hex transaction ID, optionally restricted to one connection."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns stored-identity or SQLite read errors."]
    pub fn onchain_txid_event_ids_batch(
        &self,
        txids: &[String],
        connection: Option<ConnectionId>,
    ) -> Result<BTreeMap<String, Vec<EventId>>, StorageError> {
        self.view().onchain_txid_event_ids_batch(txids, connection)
    }

    pub(crate) fn event_connection_ids_batch(
        &self,
        event_ids: &[EventId],
    ) -> Result<BTreeMap<EventId, Vec<ConnectionId>>, StorageError> {
        self.view().event_connection_ids_batch(event_ids)
    }
}
