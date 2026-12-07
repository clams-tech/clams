#![doc = r" Reads of connection records and root information."]

use crate::api::{ConnectionCursor, ConnectionRecord, Page, PageLimit, RootInfo, StorageError};
use clams_journal::plugin::PluginId;
use clams_ledger::ConnectionId;
use clams_ledger::Generation;
use rusqlite::{OptionalExtension, params};

use super::{SqliteReadView, decode_connection_state};
use crate::codec::{
    column, connection_blob, decode_connection, decode_connection_kind, map_sql_error,
};

pub(crate) fn connection_record_at(
    row: &rusqlite::Row<'_>,
    id: ConnectionId,
    offset: usize,
) -> rusqlite::Result<ConnectionRecord> {
    let kind = decode_connection_kind(&row.get::<_, String>(offset)?)
        .map_err(crate::codec::to_from_sql)?;
    let config_reference = row.get(column(offset, 1))?;
    let generation = Generation(row.get(column(offset, 2))?);
    let state =
        decode_connection_state(row.get(column(offset, 3))?).map_err(crate::codec::to_from_sql)?;
    Ok(ConnectionRecord {
        id,
        kind,
        config_reference,
        generation,
        state,
    })
}

impl SqliteReadView {
    #[doc = r" Inspects immutable root identity and current revisions."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns adapter access or corruption errors when root identity or counters cannot be read."]
    pub fn root_info(&self) -> Result<RootInfo, StorageError> {
        Ok(self.root.clone())
    }

    #[doc = r" Looks up one connection, including a deleted connection."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns adapter access errors or corruption errors if the committed record cannot be read or decoded."]
    pub fn connection(
        &self,
        connection_id: ConnectionId,
    ) -> Result<Option<ConnectionRecord>, StorageError> {
        self.connection
            .query_row(
                "SELECT kind, config_reference, generation, state FROM connections WHERE id = ?1",
                params![connection_blob(connection_id)],
                |row| connection_record_at(row, connection_id, 0),
            )
            .optional()
            .map_err(|error| map_sql_error("reading connection", error))
    }

    #[doc = r" The plugin a plugin connection syncs through; `None` for another kind or an unknown connection."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns adapter access errors, or corruption when the stored plugin id is invalid."]
    pub fn connection_plugin(
        &self,
        connection_id: ConnectionId,
    ) -> Result<Option<PluginId>, StorageError> {
        let stored: Option<String> = self
            .connection
            .query_row(
                "SELECT plugin_id FROM connections WHERE id = ?1",
                params![connection_blob(connection_id)],
                |row| row.get(0),
            )
            .optional()
            .map_err(|error| map_sql_error("reading connection plugin", error))?
            .flatten();
        stored
            .map(|text| text.parse())
            .transpose()
            .map_err(StorageError::corrupt_because("stored plugin id is invalid"))
    }

    #[doc = r" The sanitized error message and UTC epoch seconds of the most recent failed sync, if any."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns adapter access errors when the connection record cannot be read."]
    pub fn connection_last_sync_error(
        &self,
        connection_id: ConnectionId,
    ) -> Result<Option<(String, i64)>, StorageError> {
        let row: Option<(Option<String>, Option<i64>)> = self
            .connection
            .query_row(
                "SELECT last_sync_error, last_sync_error_at FROM connections WHERE id = ?1",
                params![connection_blob(connection_id)],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .map_err(|error| map_sql_error("reading connection last sync error", error))?;
        Ok(match row {
            Some((Some(message), Some(at))) => Some((message, at)),
            _ => None,
        })
    }

    #[doc = r" Lists active and deleting connection generations with a bounded keyset page."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns query/cursor or resource-limit errors when the request cannot be covered, and adapter or corruption errors when retained evidence cannot be read."]
    pub fn connections(
        &self,
        cursor: Option<&ConnectionCursor>,
        limit: PageLimit,
    ) -> Result<Page<ConnectionRecord, ConnectionCursor>, StorageError> {
        if cursor.is_some_and(|cursor| {
            cursor.root_id != self.root.root_id || cursor.data_revision != self.root.data_revision
        }) {
            return Err(StorageError::stale_cursor("connections"));
        }
        let after = cursor.map_or_else(Vec::new, |cursor| connection_blob(cursor.last_id).to_vec());
        let mut statement = self.connection.prepare_cached("SELECT id, kind, config_reference, generation, state FROM connections WHERE id > ?1 ORDER BY id LIMIT ?2").map_err(|error| map_sql_error("preparing connection page", error))?;
        let rows = statement
            .query_map(
                params![after, crate::read::fetch_limit(limit.rows())],
                |row| {
                    let bytes: Vec<u8> = row.get(0)?;
                    let id = decode_connection(&bytes).map_err(crate::codec::to_from_sql)?;
                    connection_record_at(row, id, 1)
                },
            )
            .map_err(|error| map_sql_error("querying connection page", error))?;
        let mut items = Vec::new();
        let mut has_more = false;
        for row in rows {
            if items.len() == super::checked_page_rows(limit.rows())? {
                has_more = true;
                break;
            }
            let record = row.map_err(|error| map_sql_error("decoding connection page", error))?;
            items.push(record);
        }
        let next = has_more
            .then(|| {
                items.last().map(|record| ConnectionCursor {
                    root_id: self.root.root_id,
                    data_revision: self.root.data_revision,
                    last_id: record.id,
                })
            })
            .flatten();
        Ok(Page { items, next })
    }
}
