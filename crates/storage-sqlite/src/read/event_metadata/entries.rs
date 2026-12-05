#![doc = "Filtered event metadata pages, single-event detail, exact counts and deletion impact."]

use std::collections::BTreeSet;

use clams_ledger::{ConnectionId, JournalId};
use clams_source::EventId;
use rusqlite::{Connection, params, params_from_iter, types::Value};

use crate::SqliteReadView;
use crate::api::event_metadata::{
    ConnectionDeletionImpact, EventMetadata, EventMetadataCounts, EventMetadataEntry,
    EventMetadataField, EventMetadataFilter, EventMetadataStatus,
};
use crate::api::{Page, PageLimit, StorageError};
use crate::codec::{connection_blob, map_sql_error};
use crate::event_metadata::{NON_EMPTY_METADATA_SQL, RETAINED_EVENT_SQL};

const HYDRATE_BATCH: usize = 32;

const CONNECTION_EVENT_SQL: &str = "(EXISTS(SELECT 1 FROM journals j JOIN postings p ON p.journal_key=j.journal_key JOIN instruments i ON i.instrument_key=p.instrument_key WHERE j.canonical_entity_id=m.event_id AND i.connection_id=?1) OR EXISTS(SELECT 1 FROM issues s WHERE s.event_id=m.event_id AND s.connection_id=?1))";

impl SqliteReadView {
    #[doc = "Pages saved non-empty event metadata matching `filter` in event-ID order."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns page-limit, stored-identity or SQLite errors."]
    pub fn event_metadata_entries_page(
        &self,
        filter: &EventMetadataFilter,
        after: Option<&EventId>,
        limit: PageLimit,
    ) -> Result<Page<EventMetadataEntry, EventId>, StorageError> {
        let rows = super::super::checked_page_rows(limit.rows())?;
        let (where_sql, mut values) = filter_clause(filter, after);
        values.push(Value::Integer(super::super::fetch_limit(limit.rows())));
        let sql = format!(
            "SELECT m.event_id, ({RETAINED_EVENT_SQL}) FROM event_metadata m WHERE {where_sql} ORDER BY m.event_id LIMIT ?"
        );
        let mut statement = self
            .connection
            .prepare(&sql)
            .map_err(|error| map_sql_error("preparing filtered event metadata page", error))?;
        let mut listed = statement
            .query_map(params_from_iter(values), |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, bool>(1)?))
            })
            .map_err(|error| map_sql_error("querying filtered event metadata page", error))?
            .map(|row| {
                let (id, retained) = row.map_err(|error| {
                    map_sql_error("reading filtered event metadata page", error)
                })?;
                let id = EventId::new(&id).map_err(StorageError::corrupt_because(
                    "invalid event metadata identity",
                ))?;
                Ok((id, status_of(retained)))
            })
            .collect::<Result<Vec<_>, StorageError>>()?;
        let has_more = listed.len() > rows;
        listed.truncate(rows);
        let items = hydrate_entries(&self.connection, &listed, limit)?;
        let next = if has_more {
            items.last().map(|entry| entry.metadata.event_id.clone())
        } else {
            None
        };
        Ok(Page { items, next })
    }

    #[doc = "Reads one event's saved metadata, attachment status and published journal IDs."]
    #[doc = "Returns `None` when the event has neither saved metadata nor retained evidence."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns stored-identity or SQLite errors."]
    pub fn event_metadata_entry(
        &self,
        event_id: &EventId,
    ) -> Result<Option<EventMetadataEntry>, StorageError> {
        let stored = crate::event_metadata::batch(
            &self.connection,
            std::slice::from_ref(event_id),
            PageLimit::default(),
        )?
        .pop()
        .flatten();
        let retained = event_is_retained(&self.connection, event_id.as_str())?;
        if stored.is_none() && !retained {
            return Ok(None);
        }
        let metadata = stored.unwrap_or_else(|| EventMetadata::empty(event_id.clone()));
        let journal_ids = journal_ids_for(&self.connection, event_id.as_str())?;
        Ok(Some(EventMetadataEntry {
            metadata,
            status: status_of(retained),
            journal_ids,
        }))
    }

    #[doc = "Counts saved non-empty event metadata records split into attached and orphaned."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns SQLite read errors."]
    pub fn event_metadata_counts(&self) -> Result<EventMetadataCounts, StorageError> {
        let sql = format!(
            "SELECT count(*), COALESCE(sum(CASE WHEN ({RETAINED_EVENT_SQL}) THEN 1 ELSE 0 END), 0) FROM event_metadata m WHERE {NON_EMPTY_METADATA_SQL}"
        );
        let (total, attached): (u64, u64) = self
            .connection
            .query_row(&sql, [], |row| Ok((row.get(0)?, row.get(1)?)))
            .map_err(|error| map_sql_error("counting event metadata", error))?;
        Ok(EventMetadataCounts {
            total,
            attached,
            orphaned: total.saturating_sub(attached),
        })
    }

    #[doc = "Counts user-authored metadata, policies and transfer links linked to one connection."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns SQLite read errors."]
    pub fn connection_deletion_impact(
        &self,
        connection_id: ConnectionId,
    ) -> Result<ConnectionDeletionImpact, StorageError> {
        let blob = connection_blob(connection_id);
        let affected_metadata_events: u64 = self
            .connection
            .query_row(
                &format!(
                    "SELECT count(*) FROM event_metadata m WHERE {NON_EMPTY_METADATA_SQL} AND {CONNECTION_EVENT_SQL}"
                ),
                params![blob],
                |row| row.get(0),
            )
            .map_err(|error| map_sql_error("counting connection metadata impact", error))?;
        let has_connection_policy: bool = self
            .connection
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM connection_policies WHERE connection_id = ?1)",
                params![blob],
                |row| row.get(0),
            )
            .map_err(|error| map_sql_error("checking connection policy impact", error))?;
        let affected_transfer_links: u64 = self
            .connection
            .query_row(
                "SELECT count(*) FROM transfer_links l WHERE EXISTS(SELECT 1 FROM journals j JOIN postings p ON p.journal_key=j.journal_key JOIN instruments i ON i.instrument_key=p.instrument_key WHERE (j.journal_id=l.from_journal OR j.journal_id=l.to_journal) AND i.connection_id=?1)",
                params![blob],
                |row| row.get(0),
            )
            .map_err(|error| map_sql_error("counting connection transfer link impact", error))?;
        Ok(ConnectionDeletionImpact {
            affected_metadata_events,
            has_connection_policy,
            affected_transfer_links,
        })
    }

    #[doc = "Returns the subset of `ids` present as published `journals.journal_id` rows."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns SQLite read errors."]
    pub fn existing_journal_ids(&self, ids: &[&str]) -> Result<BTreeSet<String>, StorageError> {
        let mut present = BTreeSet::new();
        if ids.is_empty() {
            return Ok(present);
        }
        let mut unique = ids.to_vec();
        unique.sort_unstable();
        unique.dedup();
        for chunk in unique.chunks(crate::codec::SQLITE_VARIABLE_CHUNK) {
            let placeholders = (1..=chunk.len())
                .map(|index| format!("?{index}"))
                .collect::<Vec<_>>()
                .join(",");
            let sql =
                format!("SELECT journal_id FROM journals WHERE journal_id IN ({placeholders})");
            let mut statement = self
                .connection
                .prepare(&sql)
                .map_err(|error| map_sql_error("preparing journal existence lookup", error))?;
            let values: Vec<Value> = chunk
                .iter()
                .map(|id| Value::Text((*id).to_owned()))
                .collect();
            let rows = statement
                .query_map(params_from_iter(values), |row| row.get::<_, String>(0))
                .map_err(|error| map_sql_error("querying journal existence", error))?;
            for row in rows {
                present.insert(
                    row.map_err(|error| map_sql_error("reading existing journal id", error))?,
                );
            }
        }
        Ok(present)
    }
}

const fn status_of(retained: bool) -> EventMetadataStatus {
    if retained {
        EventMetadataStatus::Attached
    } else {
        EventMetadataStatus::Orphaned
    }
}

fn event_is_retained(connection: &Connection, event_id: &str) -> Result<bool, StorageError> {
    connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM journals WHERE canonical_entity_id=?1) OR EXISTS(SELECT 1 FROM statement_heads WHERE id=?1) OR EXISTS(SELECT 1 FROM issues WHERE event_id=?1)",
            [event_id],
            |row| row.get(0),
        )
        .map_err(|error| map_sql_error("checking retained event", error))
}

fn filter_clause(filter: &EventMetadataFilter, after: Option<&EventId>) -> (String, Vec<Value>) {
    let mut predicates = vec![
        NON_EMPTY_METADATA_SQL.to_owned(),
        "m.event_id > ?".to_owned(),
    ];
    let mut values = vec![Value::Text(
        after.map_or_else(String::new, |id| id.as_str().to_owned()),
    )];
    if let Some(status) = filter.status {
        match status {
            EventMetadataStatus::Attached => predicates.push(format!("({RETAINED_EVENT_SQL})")),
            EventMetadataStatus::Orphaned => predicates.push(format!("NOT ({RETAINED_EVENT_SQL})")),
        }
    }
    for tag in &filter.tags {
        predicates.push(
            "EXISTS(SELECT 1 FROM event_metadata_tags t WHERE t.event_id = m.event_id AND t.tag = ?)"
                .to_owned(),
        );
        values.push(Value::Text(tag.clone()));
    }
    for field in &filter.fields {
        predicates.push(field_predicate(*field).to_owned());
    }
    if let Some(note) = filter.note_contains.as_deref() {
        predicates.push("instr(m.note_search, ?) > 0".to_owned());
        values.push(Value::Text(
            crate::api::event_metadata::normalize_event_note_search(note),
        ));
    }
    if let Some(connection_id) = filter.connection_id {
        let blob = connection_blob(connection_id).to_vec();
        predicates.push(
            "(EXISTS(SELECT 1 FROM journals j JOIN postings p ON p.journal_key=j.journal_key JOIN instruments i ON i.instrument_key=p.instrument_key WHERE j.canonical_entity_id=m.event_id AND i.connection_id=?) OR EXISTS(SELECT 1 FROM issues s WHERE s.event_id=m.event_id AND s.connection_id=?))"
                .to_owned(),
        );
        values.push(Value::Blob(blob.clone()));
        values.push(Value::Blob(blob));
    }
    (predicates.join(" AND "), values)
}

const fn field_predicate(field: EventMetadataField) -> &'static str {
    match field {
        EventMetadataField::Note => "m.note IS NOT NULL",
        EventMetadataField::Tag => {
            "EXISTS(SELECT 1 FROM event_metadata_tags t WHERE t.event_id = m.event_id)"
        }
        EventMetadataField::Excluded => "m.excluded = 1",
        EventMetadataField::Rate => "m.rate_pair IS NOT NULL",
        EventMetadataField::Treatment => "m.tax_treatment IS NOT NULL",
        EventMetadataField::Custody => "m.custody_asset_account IS NOT NULL",
        EventMetadataField::Account => {
            "EXISTS(SELECT 1 FROM journal_account_adjustments a WHERE a.event_id = m.event_id)"
        }
    }
}

fn hydrate_entries(
    connection: &Connection,
    listed: &[(EventId, EventMetadataStatus)],
    limit: PageLimit,
) -> Result<Vec<EventMetadataEntry>, StorageError> {
    let mut items = Vec::with_capacity(listed.len());
    for chunk in listed.chunks(HYDRATE_BATCH) {
        let ids: Vec<EventId> = chunk.iter().map(|(id, _)| id.clone()).collect();
        let records = crate::event_metadata::batch(connection, &ids, limit)?;
        for ((id, status), record) in chunk.iter().zip(records) {
            let metadata = record.ok_or_else(|| {
                StorageError::Corruption("filtered metadata page lost a listed record".to_owned())
            })?;
            let journal_ids = journal_ids_for(connection, id.as_str())?;
            items.push(EventMetadataEntry {
                metadata,
                status: *status,
                journal_ids,
            });
        }
    }
    Ok(items)
}

pub(super) fn journal_ids_for(
    connection: &Connection,
    event_id: &str,
) -> Result<Vec<JournalId>, StorageError> {
    let mut statement = connection
        .prepare_cached(
            "SELECT journal_id FROM journals WHERE canonical_entity_id=?1 ORDER BY journal_id",
        )
        .map_err(|error| map_sql_error("preparing event journal IDs", error))?;
    let rows = statement
        .query_map([event_id], |row| row.get::<_, String>(0))
        .map_err(|error| map_sql_error("querying event journal IDs", error))?;
    let mut ids = Vec::new();
    for row in rows {
        let text = row.map_err(|error| map_sql_error("reading event journal IDs", error))?;
        ids.push(
            JournalId::new(&text)
                .map_err(StorageError::corrupt_because("invalid event journal ID"))?,
        );
    }
    ids.sort_unstable();
    Ok(ids)
}
