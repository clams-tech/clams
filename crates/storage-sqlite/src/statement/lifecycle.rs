#![doc = r" Statement archive existence checks and deletion guards."]

use super::{Connection, StorageError, sql};
use crate::codec::connection_blob;
use clams_ledger::ConnectionId;
fn has_archive(connection: &Connection, wallet: ConnectionId) -> Result<bool, StorageError> {
    connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM statement_files WHERE wallet_id=?1)",
            [connection_blob(wallet)],
            |r| r.get(0),
        )
        .map_err(sql)
}
impl crate::SqliteStorage {
    #[doc = r" Whether any statement original is retained for this connection."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns adapter errors."]
    pub fn statement_history_exists(&self, wallet: ConnectionId) -> Result<bool, StorageError> {
        has_archive(&self.connection, wallet)
    }

    #[doc = r" Newest import time of any statement original retained for this connection, in Unix milliseconds."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns adapter errors."]
    pub fn statement_last_imported_millis(
        &self,
        wallet: ConnectionId,
    ) -> Result<Option<i64>, StorageError> {
        self.connection
            .query_row(
                "SELECT max(imported_at_ms) FROM statement_files WHERE wallet_id=?1",
                [connection_blob(wallet)],
                |r| r.get(0),
            )
            .map_err(sql)
    }
}
#[doc = r" Statements retain immutable history; ordinary connection cleanup cannot remove it."]
pub(crate) fn guard_deletion(
    connection: &Connection,
    wallet: ConnectionId,
) -> Result<(), StorageError> {
    if has_archive(connection, wallet)? {
        return Err(StorageError::InvalidInput(
            "deletion of a wallet with retained statement history is not supported".into(),
        ));
    }
    Ok(())
}
pub(super) fn guard_archive(connection: &Connection, wallet: &str) -> Result<(), StorageError> {
    let wallet = wallet
        .parse::<ConnectionId>()
        .map_err(|e| StorageError::InvalidInput(e.to_string()))?;
    let deleting: bool = connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM connections WHERE id=?1 AND state=2)",
            [wallet.as_bytes().as_slice()],
            |r| r.get(0),
        )
        .map_err(sql)?;
    if deleting {
        return Err(StorageError::InvalidInput(
            "cannot archive statements for a wallet with connection deletion history".into(),
        ));
    }
    Ok(())
}
