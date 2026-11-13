#![doc = r" Application of metadata change sets."]

use super::{
    MetadataChangeSet, Revision, SqliteStorage, StorageError, begin_write,
    bump_journal_metadata_revision, bump_revision, map_sql_error, params, to_sql_u64,
};

impl SqliteStorage {
    #[doc = r" Atomically applies metadata/rule replacements and returns the new root revision."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns validation errors for invalid metadata, and adapter errors if persistence fails."]
    pub fn apply_metadata(
        &mut self,
        changes: &MetadataChangeSet,
    ) -> Result<Revision, StorageError> {
        changes.validate()?;
        let transaction = begin_write(&mut self.connection, "applying metadata")?;
        let revision = stage_metadata(&transaction, changes)?;
        transaction
            .commit()
            .map_err(|error| map_sql_error("committing metadata", error))?;
        Ok(revision)
    }
}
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
        let revision = bump_revision(&transaction)?;
        bump_journal_metadata_revision(&transaction)?;
        transaction
            .commit()
            .map_err(|error| map_sql_error("committing event metadata", error))?;
        Ok(revision)
    }
}

#[doc = "Stages the existing metadata replacements and root revision in the caller's write transaction."]
pub(super) fn stage_metadata(
    transaction: &rusqlite::Transaction<'_>,
    changes: &MetadataChangeSet,
) -> Result<Revision, StorageError> {
    let revision = bump_revision(transaction)?;
    for record in &changes.records {
        transaction
            .execute(
                "INSERT INTO metadata(id, kind, version, value, revision) VALUES(?1, ?2, ?3, ?4, ?5) ON CONFLICT(id) DO UPDATE SET kind = excluded.kind, version = excluded.version, value = excluded.value, revision = excluded.revision",
                params![record.id, record.kind, record.version, record.value, to_sql_u64(record.revision.0, "metadata revision")?],
            )
            .map_err(|error| map_sql_error("writing metadata", error))?;
        transaction
            .execute(
                "DELETE FROM metadata_tags WHERE metadata_id = ?1",
                params![record.id],
            )
            .map_err(|error| map_sql_error("replacing metadata tags", error))?;
        for tag in &record.tags {
            transaction
                .execute(
                    "INSERT INTO metadata_tags(metadata_id, tag) VALUES(?1, ?2)",
                    params![record.id, tag],
                )
                .map_err(|error| map_sql_error("writing metadata tags", error))?;
        }
    }
    Ok(revision)
}
