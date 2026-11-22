#![doc = "Reads and writes the source or import network bound to a connection."]

use crate::SqliteReadView;
use crate::api::StorageError;
use crate::codec::{connection_blob, map_sql_error};
use clams_ledger::ConnectionId;
use rusqlite::{OptionalExtension as _, Transaction, params};

#[doc = r" Reads the stored source network text, or `None` before the connection's first sync."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Fails on database errors."]
pub(crate) fn stored_network(
    connection: &rusqlite::Connection,
    connection_id: ConnectionId,
) -> Result<Option<String>, StorageError> {
    connection
        .query_row(
            "SELECT network FROM connections WHERE id = ?1",
            params![connection_blob(connection_id)],
            |row| row.get(0),
        )
        .optional()
        .map(Option::flatten)
        .map_err(|error| map_sql_error("reading the connection's source network", error))
}

#[doc = "Rejects a Custom import on a different network from the connection's first import."]
pub(crate) fn guard_import_network(
    db: &rusqlite::Connection,
    wallet: ConnectionId,
    network: &str,
) -> Result<(), StorageError> {
    if stored_network(db, wallet)?.is_some_and(|bound| bound != network) {
        return Err(StorageError::InvalidInput(
            "statement network differs from this connection; import it into a separate connection"
                .into(),
        ));
    }
    Ok(())
}

#[doc = r" Stores the network the source just reported, overwriting an earlier answer."]
#[doc = r""]
#[doc = r" Returns the number of rows changed: zero when the stored network already matches."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Fails on database errors, including a network the connection's kind cannot hold."]
pub(crate) fn write_network(
    transaction: &Transaction<'_>,
    connection_id: ConnectionId,
    network: &str,
) -> Result<usize, StorageError> {
    transaction
        .execute(
            "UPDATE connections SET network = ?2 WHERE id = ?1 AND network IS NOT ?2",
            params![connection_blob(connection_id), network],
        )
        .map_err(|error| map_sql_error("storing the connection's source network", error))
}

fn liquid_genesis(
    connection: &rusqlite::Connection,
    connection_id: ConnectionId,
) -> Result<Option<elements::BlockHash>, StorageError> {
    stored_network(connection, connection_id)?
        .map(|text| {
            text.parse().map_err(StorageError::corrupt_because(
                "stored Liquid genesis block hash is malformed",
            ))
        })
        .transpose()
}

impl SqliteReadView {
    #[doc = r" Reads the genesis block hash a Liquid connection's source reported at its first sync."]
    #[doc = r""]
    #[doc = r" `None` means the connection has not synced, so it has no Liquid network yet."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Fails on database errors or a malformed stored hash."]
    pub fn liquid_genesis(
        &self,
        connection_id: ConnectionId,
    ) -> Result<Option<elements::BlockHash>, StorageError> {
        liquid_genesis(&self.connection, connection_id)
    }
}
