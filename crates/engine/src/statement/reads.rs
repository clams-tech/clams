#![doc = "Reads of statement archive metadata and retained policy."]

use crate::EngineRead;
use clams_journal::statement::{StatementArchiveRecord, StatementEventRecord};
use clams_storage_sqlite::api::statement::StatementCursor;
use clams_storage_sqlite::api::{Page, PageLimit, StorageError};

impl EngineRead<'_> {
    #[doc = r" Reads file metadata and the exact retained application policy."]
    #[doc = r" # Errors"]
    #[doc = r" Returns malformed retained state or storage errors."]
    pub fn statement_archive(
        &self,
        id: &str,
    ) -> Result<Option<StatementArchiveRecord>, StorageError> {
        self.view().statement_archive(id)
    }
    #[doc = r" Reads the exact original bytes of an imported file."]
    #[doc = r" # Errors"]
    #[doc = r" Returns malformed retained state or storage errors."]
    pub fn statement_original(&self, id: &str) -> Result<Option<Vec<u8>>, StorageError> {
        self.view().statement_original(id)
    }
    #[doc = r" Reads the current interpreted statement event."]
    #[doc = r" # Errors"]
    #[doc = r" Returns malformed retained state or storage errors."]
    pub fn statement_event(&self, id: &str) -> Result<Option<StatementEventRecord>, StorageError> {
        self.view().statement_event(id)
    }
    #[doc = r" Pages current events in a bounded repeatable view."]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid cursor, bound, or storage errors."]
    pub fn statement_events(
        &self,
        cursor: Option<&StatementCursor>,
        limit: PageLimit,
    ) -> Result<Page<StatementEventRecord, StatementCursor>, StorageError> {
        self.view().statement_events(cursor, limit)
    }
    #[doc = r" Pages immutable historical revisions of an event, earliest revision first."]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid cursor, bound, or storage errors."]
    pub fn statement_event_history(
        &self,
        id: &str,
        cursor: Option<&StatementCursor>,
        limit: PageLimit,
    ) -> Result<Page<StatementEventRecord, StatementCursor>, StorageError> {
        self.view().statement_event_history(id, cursor, limit)
    }
}
