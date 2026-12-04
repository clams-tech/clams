#![doc = r" Application of metadata change sets."]

use super::{SqliteStorage, StorageError, begin_write, finish_journal_metadata_write};
use clams_ledger::Revision;

impl SqliteStorage {
    #[doc = r" Atomically applies journal presentation metadata and returns the new root revision."]
    #[doc = r""]
    #[doc = r" This advances the portable data revision and the event metadata revision."]
    #[doc = r" Immutable journal facts and projection work are unchanged."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns validation errors for invalid metadata, and adapter errors if the atomic update fails."]
    pub fn apply_event_metadata(
        &mut self,
        changes: &crate::api::event_metadata::PreparedEventMetadataChangeSet,
    ) -> Result<Revision, StorageError> {
        changes.validate()?;
        let transaction = begin_write(&mut self.connection, "applying event metadata")?;
        let records: Vec<_> = changes.records.iter().collect();
        super::metadata_adjustments::require_known_lines(&transaction, &records)?;
        for record in &changes.records {
            crate::event_metadata::replace(&transaction, record)?;
        }
        finish_journal_metadata_write(transaction, false, "committing event metadata")
    }
}
