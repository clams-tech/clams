#![doc = "Renames or deletes one tag across every event in one immediate transaction, rolling back dry runs."]

use rusqlite::{Transaction, params};

use super::{begin_write, bump_journal_metadata_revision, bump_revision};
use crate::api::checked_size_u64;
use crate::api::event_metadata::{EventTag, EventTagEdit, EventTagEditCounts};
use crate::codec::map_sql_error;
use crate::{SqliteStorage, api::StorageError};

impl SqliteStorage {
    #[doc = "Moves or removes every membership of one tag and advances each changed event's revision."]
    #[doc = "Memory and statements are constant in the number of tagged events. An edit that changes no"]
    #[doc = "membership, including a rename to the same tag, writes nothing. A dry run executes the same"]
    #[doc = "transaction and rolls it back."]
    #[doc = "# Errors"]
    #[doc = "Returns SQLite failures, including an exhausted event revision, without durable changes."]
    pub fn edit_event_tag(
        &mut self,
        edit: &EventTagEdit,
        dry_run: bool,
    ) -> Result<EventTagEditCounts, StorageError> {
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
        bump_revision(&transaction)?;
        bump_journal_metadata_revision(&transaction)?;
        if dry_run {
            transaction.rollback()
        } else {
            transaction.commit()
        }
        .map_err(|error| map_sql_error("finishing tag edit", error))?;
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
    let merged = events
        .checked_sub(moved)
        .ok_or_else(|| StorageError::Corruption("a tag membership moved twice".into()))?;
    Ok(EventTagEditCounts {
        events: checked_size_u64(events, "tagged events")?,
        merged: checked_size_u64(merged, "merged tag memberships")?,
    })
}
