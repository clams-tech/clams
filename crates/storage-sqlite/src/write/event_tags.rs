#![doc = "Renames or deletes one tag across every event in one immediate transaction, rolling back dry runs."]

use rusqlite::{Transaction, params};

use super::{begin_write, finish_journal_metadata_write};
use crate::SqliteStorage;
use crate::api::event_metadata::{EventTag, EventTagEdit, EventTagEditCounts};
use crate::api::{StorageError, WriteMode, checked_size_u64};
use crate::codec::map_sql_error;

impl SqliteStorage {
    #[doc = "Moves or removes every membership of one tag and advances each changed event's revision."]
    #[doc = "Memory and statements are constant in the number of tagged events. An edit that changes no"]
    #[doc = "membership, including a rename to the same tag, writes nothing. [`WriteMode::DryRun`] executes"]
    #[doc = "the same transaction and rolls it back."]
    #[doc = "# Errors"]
    #[doc = "Returns SQLite failures, including an exhausted event revision, without durable changes."]
    pub fn edit_event_tag(
        &mut self,
        edit: &EventTagEdit,
        mode: WriteMode,
    ) -> Result<EventTagEditCounts, StorageError> {
        let dry_run = matches!(mode, WriteMode::DryRun);
        let (tag, target) = match edit {
            EventTagEdit::Rename { from, to } => (from, Some(to)),
            EventTagEdit::Delete(tag) => (tag, None),
        };
        if target == Some(tag) {
            return Ok(EventTagEditCounts::default());
        }
        let transaction = begin_write(&mut self.connection, "editing a tag across events")?;
        let counts = stage(&transaction, tag, target)?;
        if counts.events == 0 {
            return Ok(counts);
        }
        finish_journal_metadata_write(transaction, dry_run, "finishing tag edit")?;
        Ok(counts)
    }
}

fn stage(
    transaction: &Transaction<'_>,
    tag: &EventTag,
    target: Option<&EventTag>,
) -> Result<EventTagEditCounts, StorageError> {
    let events = transaction
        .execute(
            "UPDATE event_metadata SET revision = revision + 1 WHERE event_id IN (SELECT event_id FROM event_metadata_tags WHERE tag = ?1)",
            params![tag.as_str()],
        )
        .map_err(|error| map_sql_error("advancing tagged event revisions", error))?;
    let moved = match target {
        Some(target) => transaction
            .execute(
                "INSERT OR IGNORE INTO event_metadata_tags(event_id, tag) SELECT event_id, ?2 FROM event_metadata_tags WHERE tag = ?1",
                params![tag.as_str(), target.as_str()],
            )
            .map_err(|error| map_sql_error("renaming tag memberships", error))?,
        None => events,
    };
    transaction
        .execute(
            "DELETE FROM event_metadata_tags WHERE tag = ?1",
            params![tag.as_str()],
        )
        .map_err(|error| map_sql_error("removing tag memberships", error))?;
    if target.is_none() {
        crate::event_metadata::delete_empty_rows(transaction)?;
    }
    let merged = events
        .checked_sub(moved)
        .ok_or_else(|| StorageError::Corruption("a tag membership moved twice".into()))?;
    Ok(EventTagEditCounts {
        events: checked_size_u64(events, "tagged events")?,
        merged: checked_size_u64(merged, "merged tag memberships")?,
    })
}
