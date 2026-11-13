#![doc = "Reads live event metadata in request order, including never-edited events."]

use clams_source::EventId;
use clams_storage_sqlite::api::event_metadata::{
    EventMetadata, EventTag, EventTagUse, TaggedEvent,
};
use clams_storage_sqlite::api::{Page, PageLimit, StorageError};

use crate::EngineRead;

impl EngineRead<'_> {
    #[doc = "Pages tagged source-event memberships with retained status and the latest published journal IDs."]
    #[doc = "Review events and stored orphans remain visible without requiring fresh journals. Pages count whole events and retain every associated journal ID."]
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

    #[doc = r" Pages the distinct tags in use, in tag order, with the number of metadata records"]
    #[doc = r" carrying each. Counts include records whose event no longer has retained evidence."]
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
}
