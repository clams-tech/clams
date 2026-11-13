#![doc = "Pages indexed tag memberships as whole events with complete journal-ID associations."]

use clams_ledger::JournalId;
use clams_source::EventId;
use rusqlite::params;

use crate::api::event_metadata::{EventTag, TaggedEvent};
use crate::{
    SqliteReadView,
    api::{Page, PageLimit, StorageError},
    codec::map_sql_error,
};

impl SqliteReadView {
    #[doc = "Pages source events carrying one exact tag, including review events and stored orphans."]
    #[doc = "Each event includes all associated IDs from the current published journals, without hydration or freshness requirements. Rows count complete events, never truncated association lists."]
    #[doc = "# Errors"]
    #[doc = "Returns stored identity and backend errors."]
    pub fn tagged_event_page(
        &self,
        tag: &EventTag,
        after: Option<&EventId>,
        limit: PageLimit,
    ) -> Result<Page<TaggedEvent, EventId>, StorageError> {
        let mut statement = self.connection.prepare_cached(&format!(
            "SELECT m.event_id, ({}) FROM event_metadata_tags t JOIN event_metadata m ON m.event_id=t.event_id WHERE t.tag=?1 AND t.event_id>?2 ORDER BY t.event_id LIMIT ?3",
            crate::event_metadata::RETAINED_EVENT_SQL
        )).map_err(|error| map_sql_error("preparing tagged events", error))?;
        let keys = statement
            .query_map(
                params![
                    tag.as_str(),
                    after.map_or("", EventId::as_str),
                    super::super::fetch_limit(limit.rows())
                ],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, bool>(1)?)),
            )
            .map_err(|error| map_sql_error("querying tagged events", error))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| map_sql_error("reading tagged events", error))?;
        let row_limit = super::super::checked_page_rows(limit.rows())?;
        let mut items = Vec::new();
        let mut more = false;
        for (id, retained) in keys {
            if items.len() == row_limit {
                more = true;
                break;
            }
            let id = EventId::new(&id).map_err(StorageError::corrupt_because(
                "invalid tagged event identity",
            ))?;
            let item = self.tagged_event(id, retained)?;
            items.push(item);
        }
        let next = if more {
            items.last().map(|item| item.event_id.clone())
        } else {
            None
        };
        Ok(Page { items, next })
    }

    fn tagged_event(&self, event_id: EventId, retained: bool) -> Result<TaggedEvent, StorageError> {
        let mut event = TaggedEvent {
            event_id,
            retained,
            journal_ids: Vec::new(),
        };
        let mut statement = self
            .connection
            .prepare_cached("SELECT journal_id FROM journals WHERE canonical_entity_id=?1")
            .map_err(|error| map_sql_error("preparing event journal IDs", error))?;
        let mut rows = statement
            .query([event.event_id.as_str()])
            .map_err(|error| map_sql_error("querying event journal IDs", error))?;
        while let Some(row) = rows
            .next()
            .map_err(|error| map_sql_error("reading event journal IDs", error))?
        {
            let text: String = row
                .get(0)
                .map_err(|error| map_sql_error("decoding event journal ID", error))?;
            let id = JournalId::new(&text)
                .map_err(StorageError::corrupt_because("invalid event journal ID"))?;
            event.journal_ids.push(id);
        }
        event.journal_ids.sort_unstable();
        Ok(event)
    }
}
