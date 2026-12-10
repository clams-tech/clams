#![doc = "Reads event annotations, tag membership pages and retained event identities."]

use crate::{
    SqliteReadView,
    api::{Page, PageLimit, StorageError},
    codec::map_sql_error,
};
use clams_source::EventId;
use rusqlite::params;

mod entries;
mod tagged;
mod txid;
pub use txid::extract_onchain_txid;

impl SqliteReadView {
    #[doc = r" Reads bounded live event metadata while preserving request order and duplicates."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns query/cursor or resource-limit errors when the request cannot be covered, and adapter or corruption errors when retained evidence cannot be read."]
    pub fn event_metadata_batch(
        &self,
        ids: &[EventId],
        limit: PageLimit,
    ) -> Result<Vec<Option<crate::api::event_metadata::EventMetadata>>, StorageError> {
        crate::event_metadata::batch(&self.connection, ids, limit)
    }

    #[doc = r" Pages every live event metadata record in event-ID order, whether or not"]
    #[doc = r" its event currently produces a journal. `after` is the last event ID already seen."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns resource-limit errors when the page's encoded records exceed `limit`, and adapter or corruption errors for unreadable state."]
    pub fn event_metadata_page(
        &self,
        after: Option<&EventId>,
        limit: PageLimit,
    ) -> Result<Page<crate::api::event_metadata::EventMetadata, EventId>, StorageError> {
        let rows = usize::try_from(limit.rows())
            .map_err(|error| StorageError::backend("converting event metadata page rows", error))?;
        let mut statement = self
            .connection
            .prepare_cached(
                "SELECT event_id FROM event_metadata WHERE event_id > ?1 ORDER BY event_id LIMIT ?2",
            )
            .map_err(|error| map_sql_error("preparing event metadata page", error))?;
        let mut ids = statement
            .query_map(
                params![after.map_or("", EventId::as_str), rows.saturating_add(1)],
                |row| row.get::<_, String>(0),
            )
            .map_err(|error| map_sql_error("querying event metadata page", error))?
            .map(|id| {
                id.map_err(|error| map_sql_error("reading event metadata page", error))
                    .and_then(|id| {
                        EventId::new(&id).map_err(|error| {
                            StorageError::Corruption(format!(
                                "invalid event metadata identity: {error}"
                            ))
                        })
                    })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let has_more = ids.len() > rows;
        ids.truncate(rows);
        let mut items = Vec::with_capacity(ids.len());
        for chunk in ids.chunks(32) {
            for record in crate::event_metadata::batch(&self.connection, chunk, limit)? {
                items.push(record.ok_or_else(|| {
                    StorageError::Corruption("event metadata page lost a listed record".to_owned())
                })?);
            }
        }
        let next = if has_more { ids.last().cloned() } else { None };
        Ok(Page { items, next })
    }

    #[doc = r" Pages the distinct tags carried by live event metadata records in tag order,"]
    #[doc = r" with their record counts. `after` is the last tag already seen."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns adapter or corruption errors for unreadable state."]
    pub fn event_tag_page(
        &self,
        after: Option<&str>,
        limit: PageLimit,
    ) -> Result<Page<crate::api::event_metadata::EventTagUse, String>, StorageError> {
        let rows = usize::try_from(limit.rows())
            .map_err(|error| StorageError::backend("converting journal tag page rows", error))?;
        let mut statement = self
            .connection
            .prepare_cached(&format!(
                "SELECT t.tag, count(*), COALESCE(sum(CASE WHEN NOT ({}) THEN 1 ELSE 0 END), 0) FROM event_metadata_tags t JOIN event_metadata m ON m.event_id = t.event_id WHERE t.tag > ?1 GROUP BY t.tag ORDER BY t.tag LIMIT ?2",
                crate::event_metadata::RETAINED_EVENT_SQL
            ))
            .map_err(|error| map_sql_error("preparing journal tag page", error))?;
        let mut items = statement
            .query_map(
                params![after.unwrap_or(""), rows.saturating_add(1)],
                |row| {
                    Ok(crate::api::event_metadata::EventTagUse {
                        tag: row.get(0)?,
                        record_count: row.get(1)?,
                        orphaned_count: row.get(2)?,
                    })
                },
            )
            .map_err(|error| map_sql_error("querying journal tag page", error))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| map_sql_error("reading journal tag page", error))?;
        let has_more = items.len() > rows;
        items.truncate(rows);
        let next = if has_more {
            items.last().map(|item| item.tag.clone())
        } else {
            None
        };
        Ok(Page { items, next })
    }
    #[doc = "Reports whether a journal or an accounting issue names this exact source event."]
    #[doc = "# Errors"]
    #[doc = "Returns SQLite read failures."]
    pub fn event_has_journal_or_issue(&self, event_id: &str) -> Result<bool, StorageError> {
        self.connection.query_row("SELECT EXISTS(SELECT 1 FROM journals WHERE canonical_entity_id=?1) OR EXISTS(SELECT 1 FROM issues WHERE event_id=?1)", [event_id], |row| row.get(0)).map_err(|error| map_sql_error("looking up retained event", error))
    }

    #[doc = "Returns the earliest published journal timestamp for `event_id`, if any."]
    #[doc = "# Errors"]
    #[doc = "Returns SQLite read or timestamp decoding failures."]
    pub fn earliest_event_journal_timestamp(
        &self,
        event_id: &str,
    ) -> Result<Option<clams_ledger::Timestamp>, StorageError> {
        use rusqlite::OptionalExtension;
        let row: Option<(i64, i64)> = self
            .connection
            .query_row(
                "SELECT timestamp_seconds, timestamp_nanos FROM journals WHERE canonical_entity_id=?1 ORDER BY timestamp_seconds ASC, timestamp_nanos ASC LIMIT 1",
                [event_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .map_err(|error| map_sql_error("reading earliest event journal timestamp", error))?;
        let Some((seconds, nanos)) = row else {
            return Ok(None);
        };
        let nanos = u32::try_from(nanos).map_err(|error| {
            StorageError::Corruption(format!(
                "stored journal timestamp nanoseconds out of range: {error}"
            ))
        })?;
        clams_ledger::Timestamp::from_timestamp(seconds, nanos)
            .map(Some)
            .ok_or_else(|| StorageError::Corruption("stored journal timestamp out of range".into()))
    }
}
