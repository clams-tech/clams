#![doc = "Renames or deletes one tag across every event through the storage owner's atomic transaction."]

use clams_storage_sqlite::api::StorageError;
use clams_storage_sqlite::api::event_metadata::{EventTagEdit, EventTagEditCounts};

use crate::{Engine, WriteMode};

impl Engine {
    #[doc = "Applies one book-wide tag edit in one transaction; dry runs roll it back."]
    #[doc = "Journals need no reprocessing because tags only annotate their source events."]
    #[doc = "# Errors"]
    #[doc = "Returns storage failures without durable changes."]
    pub fn edit_event_tag(
        &mut self,
        edit: &EventTagEdit,
        mode: WriteMode,
    ) -> Result<EventTagEditCounts, StorageError> {
        self.store.edit_event_tag(edit, mode)
    }
}
