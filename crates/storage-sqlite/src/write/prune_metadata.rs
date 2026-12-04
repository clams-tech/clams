#![doc = "Removes all orphaned event metadata records in one immediate transaction, rolling back dry runs."]

use clams_source::EventId;

use super::{begin_write, finish_journal_metadata_write};
use crate::api::{StorageError, WriteMode, event_metadata::PruneOrphansOutcome};
use crate::codec::map_sql_error;
use crate::event_metadata::{NON_EMPTY_METADATA_SQL, RETAINED_EVENT_SQL};
use crate::{SqliteStorage, read_root};

impl SqliteStorage {
    #[doc = "Deletes every event metadata record whose event has no retained journal, statement head or issue."]
    #[doc = "In [`WriteMode::DryRun`], stages the same deletion and rolls it back without writing."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns stored-identity or SQLite errors without partial changes."]
    pub fn prune_orphaned_event_metadata(
        &mut self,
        mode: WriteMode,
    ) -> Result<PruneOrphansOutcome, StorageError> {
        let dry_run = matches!(mode, WriteMode::DryRun);
        let transaction = begin_write(&mut self.connection, "pruning orphaned event metadata")?;
        let orphan_ids = orphaned_ids(&transaction)?;
        if orphan_ids.is_empty() {
            let revision = read_root(&transaction)?.data_revision;
            return Ok(PruneOrphansOutcome {
                revision,
                removed: Vec::new(),
            });
        }
        let removed = crate::event_metadata::batch_records(&transaction, &orphan_ids)?
            .into_iter()
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| {
                StorageError::Corruption("orphan prune lost a listed metadata record".to_owned())
            })?;
        transaction
            .execute(
                &format!(
                    "DELETE FROM event_metadata WHERE event_id IN (SELECT m.event_id FROM event_metadata m WHERE NOT ({RETAINED_EVENT_SQL}))"
                ),
                [],
            )
            .map_err(|error| map_sql_error("deleting orphaned event metadata", error))?;
        let revision = finish_journal_metadata_write(
            transaction,
            dry_run,
            "finishing orphaned metadata prune",
        )?;
        Ok(PruneOrphansOutcome { revision, removed })
    }
}

fn orphaned_ids(transaction: &rusqlite::Connection) -> Result<Vec<EventId>, StorageError> {
    let sql = format!(
        "SELECT m.event_id FROM event_metadata m WHERE {NON_EMPTY_METADATA_SQL} AND NOT ({RETAINED_EVENT_SQL}) ORDER BY m.event_id"
    );
    let mut statement = transaction
        .prepare(&sql)
        .map_err(|error| map_sql_error("preparing orphaned metadata ids", error))?;
    let rows = statement
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(|error| map_sql_error("querying orphaned metadata ids", error))?;
    let mut ids = Vec::new();
    for row in rows {
        let text = row.map_err(|error| map_sql_error("reading orphaned metadata id", error))?;
        ids.push(
            EventId::new(&text)
                .map_err(StorageError::corrupt_because("invalid orphaned event ID"))?,
        );
    }
    Ok(ids)
}
