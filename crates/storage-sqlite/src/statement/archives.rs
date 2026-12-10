#![doc = "Paged summaries of retained statement archives and pre-deletion impact counts."]

use clams_journal::statement::{MAX_STATEMENT_ARCHIVE_ID_BYTES, StatementArchive};
use clams_ledger::{ConnectionId, Revision};
use rusqlite::{Connection, params};

use super::{sql, valid_archive_key};
use crate::SqliteReadView;
use crate::api::statement::{
    StatementArchiveCursor, StatementArchiveSummary, StatementDeletionImpact,
};
use crate::api::{Page, PageLimit, StorageError};
use crate::codec::connection_blob;
use crate::event_metadata::NON_EMPTY_METADATA_SQL;
use crate::write::to_sql_u64;

const REMOVED_EVENTS_CTE: &str = "WITH removed(id) AS (\
    SELECT h.id \
    FROM statement_heads h \
    JOIN statement_events e ON e.id = h.id AND e.revision = h.revision \
    WHERE e.archive_id = ?1 \
      AND NOT EXISTS (\
          SELECT 1 FROM statement_events prev \
          WHERE prev.id = h.id AND prev.archive_id <> ?1\
      )\
)";

impl SqliteReadView {
    #[doc = "Pages retained statement archive summaries for `wallet`, newest import revision first."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects stale cursors, oversized page limits or SQLite failures."]
    pub fn statement_archives_page(
        &self,
        wallet: ConnectionId,
        after: Option<&StatementArchiveCursor>,
        limit: PageLimit,
    ) -> Result<Page<StatementArchiveSummary, StatementArchiveCursor>, StorageError> {
        if let Some(cursor) = after
            && !archive_cursor_is_current(self, cursor, wallet)
        {
            return Err(StorageError::stale_cursor("statement archive"));
        }
        let maximum = crate::read::checked_page_rows(limit.rows())?;
        let fetch = crate::read::fetch_limit(limit.rows());
        let (has_cursor, after_rev, after_id) = match after {
            Some(cursor) => (
                1_i64,
                to_sql_u64(cursor.after_revision.0, "statement archive revision")?,
                cursor.after_id.as_str(),
            ),
            None => (0_i64, 0_i64, ""),
        };
        let mut statement = self
            .connection
            .prepare_cached(
                "SELECT f.id, f.source, f.policy_binding, f.imported_at_ms, f.revision, length(f.file), \
                 (SELECT count(*) FROM statement_rows r WHERE r.file_id = f.id), \
                 (SELECT count(*) FROM statement_events e WHERE e.archive_id = f.id), \
                 (SELECT count(*) FROM statement_events e JOIN statement_heads h ON h.id = e.id AND h.revision = e.revision WHERE e.archive_id = f.id) \
                 FROM statement_files f \
                 WHERE f.wallet_id = ?1 \
                   AND (?2 = 0 OR f.revision < ?3 OR (f.revision = ?3 AND f.id > ?4)) \
                 ORDER BY f.revision DESC, f.id ASC \
                 LIMIT ?5",
            )
            .map_err(sql)?;
        let wallet_text = wallet.to_string();
        let mut rows = statement
            .query(params![
                connection_blob(wallet),
                has_cursor,
                after_rev,
                after_id,
                fetch
            ])
            .map_err(sql)?;
        let mut items = Vec::new();
        let mut more = false;
        while let Some(row) = rows.next().map_err(sql)? {
            if items.len() == maximum {
                more = true;
                break;
            }
            items.push(decode_archive_summary(row, &wallet_text)?);
        }
        let next = if more {
            items.last().map(|item| StatementArchiveCursor {
                root_id: self.root.root_id,
                revision: self.root.data_revision,
                wallet_id: wallet,
                after_revision: item.revision,
                after_id: item.archive.id.clone(),
            })
        } else {
            None
        };
        Ok(Page { items, next })
    }

    #[doc = "Counts events, metadata and transfer links affected by deleting `archive_id` from `wallet`."]
    #[doc = "Returns `Ok(None)` when `archive_id` is not stored on `wallet`."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects invalid archive identities and returns SQLite failures."]
    pub fn statement_deletion_impact(
        &self,
        wallet: ConnectionId,
        archive_id: &str,
    ) -> Result<Option<StatementDeletionImpact>, StorageError> {
        valid_archive_key(archive_id)?;
        let exists: bool = self
            .connection
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM statement_files WHERE id = ?1 AND wallet_id = ?2)",
                params![archive_id, connection_blob(wallet)],
                |row| row.get(0),
            )
            .map_err(sql)?;
        if !exists {
            return Ok(None);
        }
        let (removed_events, reverted_events) =
            event_deletion_counts(&self.connection, archive_id)?;
        let affected_metadata_events: u64 = self
            .connection
            .query_row(
                &format!(
                    "{REMOVED_EVENTS_CTE} \
                     SELECT count(*) FROM event_metadata m \
                     WHERE {NON_EMPTY_METADATA_SQL} \
                       AND m.event_id IN (SELECT id FROM removed)"
                ),
                params![archive_id],
                |row| row.get(0),
            )
            .map_err(sql)?;
        let affected_transfer_links: u64 = self
            .connection
            .query_row(
                "SELECT count(*) FROM transfer_links l \
                 WHERE EXISTS (\
                     SELECT 1 \
                     FROM journals j \
                     JOIN statement_heads h ON h.id = j.canonical_entity_id \
                     JOIN statement_events e ON e.id = h.id AND e.revision = h.revision \
                     WHERE (j.journal_id = l.from_journal OR j.journal_id = l.to_journal) \
                       AND e.archive_id = ?1\
                 )",
                params![archive_id],
                |row| row.get(0),
            )
            .map_err(sql)?;
        Ok(Some(StatementDeletionImpact {
            removed_events,
            reverted_events,
            affected_metadata_events,
            affected_transfer_links,
        }))
    }
}

fn archive_cursor_is_current(
    view: &SqliteReadView,
    cursor: &StatementArchiveCursor,
    wallet: ConnectionId,
) -> bool {
    cursor.root_id == view.root.root_id
        && cursor.revision == view.root.data_revision
        && cursor.wallet_id == wallet
        && !cursor.after_id.is_empty()
        && cursor.after_id.len() <= MAX_STATEMENT_ARCHIVE_ID_BYTES
        && i64::try_from(cursor.after_revision.0).is_ok()
}

fn decode_archive_summary(
    row: &rusqlite::Row<'_>,
    wallet_text: &str,
) -> Result<StatementArchiveSummary, StorageError> {
    Ok(StatementArchiveSummary {
        archive: StatementArchive {
            id: row.get(0).map_err(sql)?,
            wallet_id: wallet_text.to_owned(),
            source: row.get(1).map_err(sql)?,
            policy_binding: row.get(2).map_err(sql)?,
            imported_at_millis: row.get(3).map_err(sql)?,
        },
        revision: Revision(row.get(4).map_err(sql)?),
        byte_len: row.get(5).map_err(sql)?,
        row_count: row.get(6).map_err(sql)?,
        event_count: row.get(7).map_err(sql)?,
        active_event_count: row.get(8).map_err(sql)?,
    })
}

fn event_deletion_counts(
    connection: &Connection,
    archive_id: &str,
) -> Result<(u64, u64), StorageError> {
    let reverted: u64 = connection
        .query_row(
            "SELECT count(*) \
             FROM statement_heads h \
             JOIN statement_events e ON e.id = h.id AND e.revision = h.revision \
             WHERE e.archive_id = ?1 \
               AND EXISTS (SELECT 1 FROM statement_events prev WHERE prev.id = h.id AND prev.archive_id <> ?1)",
            params![archive_id],
            |row| row.get(0),
        )
        .map_err(sql)?;
    let removed: u64 = connection
        .query_row(
            "SELECT count(*) \
             FROM statement_heads h \
             JOIN statement_events e ON e.id = h.id AND e.revision = h.revision \
             WHERE e.archive_id = ?1 \
               AND NOT EXISTS (SELECT 1 FROM statement_events prev WHERE prev.id = h.id AND prev.archive_id <> ?1)",
            params![archive_id],
            |row| row.get(0),
        )
        .map_err(sql)?;
    Ok((removed, reverted))
}
