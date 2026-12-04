#![doc = r" Validation, upsert and deletion of source stream cursors."]

use serde::Serialize;

use crate::api::StorageError;
use clams_ledger::ConnectionId;
use rusqlite::{Transaction, params};

use super::chain_checkpoint::{MAX_CURSOR_BYTES, SourceCursor};
use super::limits::check_bound;
use crate::codec::{connection_blob, hex_lower, map_sql_error};

const MAX_STREAM_BYTES: usize = 64;
pub(crate) const SOURCE_CURSOR_VERSION: u32 = 1;

#[derive(Serialize)]
struct PersistedSourceCursor {
    version: u32,
    cursor: String,
}

#[doc = "Checks one cursor against the stream-name and byte bounds."]
pub(super) fn validate_cursor(cursor: &SourceCursor) -> Result<(), StorageError> {
    if cursor.stream.is_empty() || cursor.stream.len() > MAX_STREAM_BYTES {
        return Err(StorageError::InvalidInput(
            "cursor stream name must be 1 to 64 bytes".to_owned(),
        ));
    }
    check_bound("source cursor bytes", MAX_CURSOR_BYTES, cursor.cursor.len())?;
    Ok(())
}

#[doc = "Stores `cursor` for `(connection_id, stream)` inside the caller's checkpoint transaction."]
#[doc = ""]
#[doc = "Record-source checkpoint writers call this next to their record upserts so the cursor"]
#[doc = "advances in the same commit."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Rejects an empty or over-long stream name or an over-long cursor."]
pub(crate) fn upsert_cursor(
    transaction: &Transaction<'_>,
    connection_id: ConnectionId,
    cursor: &SourceCursor,
) -> Result<usize, StorageError> {
    validate_cursor(cursor)?;
    let encoded = serde_json::to_vec(&PersistedSourceCursor {
        version: SOURCE_CURSOR_VERSION,
        cursor: hex_lower(&cursor.cursor),
    })
    .map_err(StorageError::invalid_because("encoding source cursor"))?;
    transaction
        .prepare_cached(
            "INSERT INTO source_cursors(connection_id, stream, cursor) VALUES(?1, ?2, ?3) \
             ON CONFLICT(connection_id, stream) DO UPDATE SET cursor = excluded.cursor WHERE cursor IS NOT excluded.cursor",
        )
        .and_then(|mut statement| {
            statement.execute(params![
                connection_blob(connection_id),
                cursor.stream,
                encoded
            ])
        })
        .map_err(|error| map_sql_error("storing source cursor", error))
}

#[doc = "Removes the cursor stored for `(connection_id, stream)` inside the caller's checkpoint transaction."]
pub(crate) fn delete_cursor(
    transaction: &Transaction<'_>,
    connection_id: ConnectionId,
    stream: &str,
) -> Result<usize, StorageError> {
    transaction
        .execute(
            "DELETE FROM source_cursors WHERE connection_id = ?1 AND stream = ?2",
            params![connection_blob(connection_id), stream],
        )
        .map_err(|error| map_sql_error("removing source cursor", error))
}
