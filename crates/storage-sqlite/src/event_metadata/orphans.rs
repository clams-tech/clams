#![doc = r" Scans stored event decisions against retained statement heads, issues and journal origins."]

use crate::api::event_metadata::EventMetadata;
use crate::api::{PageLimit, StorageError};
use clams_source::EventId;

use crate::{SqliteReadView, codec::map_sql_error};
use rusqlite::params;

const METADATA_BATCH: usize = 32;

pub(crate) const RETAINED_EVENT_SQL: &str = "EXISTS(SELECT 1 FROM journals j WHERE j.canonical_entity_id=m.event_id) OR EXISTS(SELECT 1 FROM statement_heads h WHERE h.id=m.event_id) OR EXISTS(SELECT 1 FROM issues i WHERE i.event_id=m.event_id)";

#[doc = r" One page of stored event metadata classified against retained event evidence."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EventMetadataScan {
    #[doc = r" Records that hold a user decision but name no retained event."]
    pub orphaned: Vec<EventMetadata>,
    #[doc = r" Stored metadata records examined, orphaned or not."]
    pub scanned: u64,
    #[doc = r" Last event ID examined when more records remain."]
    pub next: Option<EventId>,
}

impl SqliteReadView {
    #[doc = "Lists user decisions whose event is absent from retained statement heads, accounting issues and journal origins."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns a corruption error for malformed stored identities and backend failures."]
    pub fn scan_event_metadata(
        &self,
        after: Option<&EventId>,
        limit: PageLimit,
    ) -> Result<EventMetadataScan, StorageError> {
        let rows = usize::try_from(limit.rows())
            .map_err(|error| StorageError::backend("converting metadata scan rows", error))?;
        let mut statement = self
            .connection
            .prepare_cached(&format!(
                "SELECT m.event_id, NOT ({}) \
                 FROM event_metadata m \
                 WHERE m.event_id > ?1 ORDER BY m.event_id LIMIT ?2",
                super::RETAINED_EVENT_SQL
            ))
            .map_err(|error| map_sql_error("preparing event metadata scan", error))?;
        let mut listed = statement
            .query_map(
                params![after.map_or("", EventId::as_str), rows.saturating_add(1)],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, bool>(1)?)),
            )
            .map_err(|error| map_sql_error("querying event metadata scan", error))?
            .map(|row| {
                let (id, absent) =
                    row.map_err(|error| map_sql_error("reading event metadata scan", error))?;
                let id = EventId::new(&id).map_err(|error| {
                    StorageError::Corruption(format!("invalid event metadata identity: {error}"))
                })?;
                Ok((id, absent))
            })
            .collect::<Result<Vec<_>, StorageError>>()?;
        let has_more = listed.len() > rows;
        listed.truncate(rows);
        let next = if has_more {
            listed.last().map(|(id, _)| id.clone())
        } else {
            None
        };
        let scanned = u64::try_from(listed.len())
            .map_err(|error| StorageError::backend("counting scanned metadata", error))?;
        let absent: Vec<EventId> = listed
            .into_iter()
            .filter_map(|(id, absent)| absent.then_some(id))
            .collect();
        let mut orphaned = Vec::new();
        for chunk in absent.chunks(METADATA_BATCH) {
            for record in crate::event_metadata::batch(&self.connection, chunk, limit)? {
                let record = record.ok_or_else(|| {
                    StorageError::Corruption("event metadata scan lost a listed record".to_owned())
                })?;
                if record.carries_user_decisions() {
                    orphaned.push(record);
                }
            }
        }
        Ok(EventMetadataScan {
            orphaned,
            scanned,
            next,
        })
    }
}
