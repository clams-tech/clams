#![doc = "Pages metadata records whose event has no retained evidence."]

use clams_source::EventId;
use clams_storage_sqlite::api::PageLimit;
use clams_storage_sqlite::api::event_metadata::EventMetadata;

use super::EventAnnotationError;
use crate::EngineRead;

#[doc = r" Metadata records whose event has no retained evidence."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OrphanedEventMetadataPage {
    #[doc = r" Records that still hold a user decision but name no retained event."]
    pub orphaned: Vec<EventMetadata>,
    #[doc = r" Stored metadata records examined for this page, orphaned or not."]
    pub scanned: u64,
    #[doc = r" Last event ID examined when more records remain; pass it as `after`."]
    pub next: Option<EventId>,
}

impl EngineRead<'_> {
    #[doc = "Finds user decisions whose event has no retained statement head, accounting issue or journal origin."]
    #[doc = "Retained review events and events waiting for processing are not orphans. Empty records are omitted."]
    #[doc = "# Errors"]
    #[doc = "Returns storage decoding and page-limit failures."]
    pub fn orphaned_event_metadata(
        &self,
        after: Option<&EventId>,
        limit: PageLimit,
    ) -> Result<OrphanedEventMetadataPage, EventAnnotationError> {
        let scan = self.view().scan_event_metadata(after, limit)?;
        Ok(OrphanedEventMetadataPage {
            orphaned: scan.orphaned,
            scanned: scan.scanned,
            next: scan.next,
        })
    }
}
