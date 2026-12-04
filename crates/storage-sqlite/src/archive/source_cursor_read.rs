#![doc = r" Read of a stored source cursor."]

use serde::Deserialize;

use crate::api::StorageError;
use clams_ledger::ConnectionId;
use rusqlite::{OptionalExtension as _, params};

use super::cursor::SOURCE_CURSOR_VERSION;
use crate::SqliteStorage;
use crate::codec::{connection_blob, hex_decode, map_sql_error};

#[derive(Deserialize)]
struct PersistedSourceCursor {
    version: u32,
    cursor: String,
}

fn decode_cursor_blob(raw: &[u8]) -> Result<Vec<u8>, StorageError> {
    let envelope: PersistedSourceCursor = serde_json::from_slice(raw).map_err(
        StorageError::corrupt_because("stored source cursor is not valid JSON"),
    )?;
    if envelope.version != SOURCE_CURSOR_VERSION {
        return Err(StorageError::UnsupportedFormat {
            component: "source cursor",
            version: envelope.version,
        });
    }
    hex_decode(&envelope.cursor)
}

impl SqliteStorage {
    #[doc = "Reads the cursor a checkpoint stored for `(connection_id, stream)`, if any."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors, unsupported cursor versions, or malformed stored JSON/hex."]
    pub fn source_cursor(
        &self,
        connection_id: ConnectionId,
        stream: &str,
    ) -> Result<Option<Vec<u8>>, StorageError> {
        let raw: Option<Vec<u8>> = self
            .connection
            .query_row(
                "SELECT cursor FROM source_cursors WHERE connection_id = ?1 AND stream = ?2",
                params![connection_blob(connection_id), stream],
                |row| row.get(0),
            )
            .optional()
            .map_err(|error| map_sql_error("reading source cursor", error))?;
        raw.as_deref().map(decode_cursor_blob).transpose()
    }
}
