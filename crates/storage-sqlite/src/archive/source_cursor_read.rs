#![doc = r" Read of a stored source cursor."]

use crate::api::StorageError;
use clams_ledger::ConnectionId;
use rusqlite::{OptionalExtension as _, params};

use crate::SqliteStorage;
use crate::codec::{connection_blob, map_sql_error};

impl SqliteStorage {
    #[doc = "Reads the cursor a checkpoint stored for `(connection_id, stream)`, if any."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors."]
    pub fn source_cursor(
        &self,
        connection_id: ConnectionId,
        stream: &str,
    ) -> Result<Option<Vec<u8>>, StorageError> {
        self.connection
            .query_row(
                "SELECT cursor FROM source_cursors WHERE connection_id = ?1 AND stream = ?2",
                params![connection_blob(connection_id), stream],
                |row| row.get(0),
            )
            .optional()
            .map_err(|error| map_sql_error("reading source cursor", error))
    }
}
