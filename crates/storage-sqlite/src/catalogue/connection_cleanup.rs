#![doc = r" Removal of a deleted connection's catalogue rows."]

use super::{
    ConnectionId, DELETED_REVISION, StorageError, Transaction, connection_blob, map_sql_error,
};

#[doc = "Releases a deleted connection's source identities and marks its configuration deleted."]
pub(crate) fn cleanup_connection_catalogue(
    tx: &Transaction<'_>,
    id: ConnectionId,
) -> Result<(), StorageError> {
    super::source_reservations::release_all(tx, id)?;
    tx.execute(
        &format!(
            "UPDATE catalogue_connection_configurations SET deleted_revision={DELETED_REVISION} WHERE id=?1 AND deleted_revision IS NULL"
        ),
        ::rusqlite::params![connection_blob(id)],
    )
    .map_err(|e| map_sql_error("retaining deleted connection configuration", e))?;
    Ok(())
}
