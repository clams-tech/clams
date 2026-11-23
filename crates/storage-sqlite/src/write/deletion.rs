#![doc = r" Deletion of a connection together with its archive rows and instruments."]

use super::{
    ConnectionId, OptionalExtension, Revision, SqliteStorage, StorageError, Transaction,
    begin_write, bump_revision, checked_next, connection_blob, connection_state_code,
    map_sql_error, params, to_sql_u64,
};
use crate::api::ConnectionState;

const ARCHIVE_TABLES: [&str; 19] = [
    "connection_material",
    "connection_policies",
    "connection_transactions",
    "watched_scripts",
    "scan_frontier_members",
    "scan_frontier",
    "source_cursors",
    "ln_invoices",
    "ln_payments",
    "ln_htlcs",
    "ln_forwards",
    "ln_channel_moves",
    "ln_chain_moves",
    "ln_channels",
    "nwc_transactions",
    "phoenixd_payments",
    "liquid_watched_scripts",
    "plugin_records",
    "movements",
];

impl SqliteStorage {
    #[doc = r" Deletes a connection in one transaction: fences stale work, removes its archive rows and movements, metadata ownership"]
    #[doc = r" and source claims, and marks its configuration deleted. Its journals drop on the next process."]
    #[doc = r" Deleting an already deleted connection changes nothing."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns a missing-dependency error if the connection was never created, and adapter errors if the transaction fails."]
    pub fn delete_connection(
        &mut self,
        connection_id: ConnectionId,
    ) -> Result<Revision, StorageError> {
        self.write_connection_deletion(connection_id, true)
    }

    #[doc = r" Runs every check and write of `delete_connection` in one transaction, then discards it."]
    #[doc = r""]
    #[doc = r" Returns the root revision `delete_connection` would return now; nothing is persisted."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the errors `delete_connection` would return."]
    pub fn preview_connection_deletion(
        &mut self,
        connection_id: ConnectionId,
    ) -> Result<Revision, StorageError> {
        self.write_connection_deletion(connection_id, false)
    }

    fn write_connection_deletion(
        &mut self,
        connection_id: ConnectionId,
        commit: bool,
    ) -> Result<Revision, StorageError> {
        let transaction = begin_write(&mut self.connection, "deleting connection")?;
        let (revision, changed) = stage_deletion(&transaction, connection_id)?;
        if commit && changed {
            transaction
                .commit()
                .map_err(|error| map_sql_error("committing connection deletion", error))?;
        } else {
            transaction
                .rollback()
                .map_err(|error| map_sql_error("discarding connection deletion", error))?;
        }
        Ok(revision)
    }
}

#[doc = r" Stages one connection deletion and returns the resulting root revision and whether it changes anything."]
fn stage_deletion(
    transaction: &Transaction<'_>,
    connection_id: ConnectionId,
) -> Result<(Revision, bool), StorageError> {
    let current = transaction
        .query_row(
            "SELECT generation, state FROM connections WHERE id = ?1",
            params![connection_blob(connection_id)],
            |row| Ok((row.get::<_, u64>(0)?, row.get::<_, i64>(1)?)),
        )
        .optional()
        .map_err(|error| map_sql_error("reading connection deletion state", error))?;
    let Some((generation, state)) = current else {
        return Err(StorageError::MissingDependency(format!(
            "connection {connection_id} was never created"
        )));
    };
    if state == connection_state_code(ConnectionState::Deleted) {
        let revision = transaction
            .query_row(
                "SELECT data_revision FROM root_state WHERE singleton = 1",
                [],
                |row| row.get(0),
            )
            .map_err(|error| map_sql_error("reading root revision", error))?;
        return Ok((Revision(revision), false));
    }
    crate::statement::guard_deletion(transaction, connection_id)?;
    for table in ARCHIVE_TABLES {
        transaction
            .execute(
                &format!("DELETE FROM {table} WHERE connection_id = ?1"),
                params![connection_blob(connection_id)],
            )
            .map_err(|error| map_sql_error("deleting connection archive rows", error))?;
    }
    transaction
        .execute(
            "DELETE FROM metadata_owners WHERE connection_id = ?1",
            params![connection_blob(connection_id)],
        )
        .map_err(|error| map_sql_error("deleting metadata owner", error))?;
    crate::catalogue::cleanup_connection_catalogue(transaction, connection_id)?;
    let deletion_generation = checked_next(generation, "connection generation")?;
    transaction
        .execute(
            "UPDATE connections SET generation = ?2, state = 2 WHERE id = ?1",
            params![
                connection_blob(connection_id),
                to_sql_u64(deletion_generation, "connection generation")?
            ],
        )
        .map_err(|error| map_sql_error("writing deletion fence", error))?;
    release_instruments(transaction)?;
    Ok((bump_revision(transaction)?, true))
}

#[doc = r" Deletes the instruments of deleted connections that no stored posting names. A deleted"]
#[doc = r" connection's journals stay until the next process replaces them, so its instruments go once"]
#[doc = r" those journals are deleted."]
pub(in crate::write) fn release_instruments(
    transaction: &rusqlite::Connection,
) -> Result<(), StorageError> {
    transaction
        .execute(
            "DELETE FROM instruments WHERE connection_id IN (SELECT id FROM connections WHERE state = 2) \
             AND NOT EXISTS(SELECT 1 FROM postings p WHERE p.instrument_key = instruments.instrument_key)",
            [],
        )
        .map(drop)
        .map_err(|error| map_sql_error("deleting the instruments of deleted connections", error))
}
