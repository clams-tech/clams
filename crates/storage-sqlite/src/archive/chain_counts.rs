#![doc = r" Counts of a connection's chain archive rows."]

use crate::api::StorageError;
use clams_ledger::ConnectionId;
use rusqlite::{OptionalExtension as _, params};

use crate::SqliteStorage;
use crate::codec::{connection_blob, map_sql_error};

#[doc = "Row counts and the data revision of one connection's chain archive."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ChainArchiveCounts {
    #[doc = "Watched scripts the connection stores."]
    pub watched_scripts: u64,
    #[doc = "Confirmed transactions attached to the connection."]
    pub transactions: u64,
    #[doc = "Number of checkpoints committed for the connection."]
    pub data_revision: u64,
}

impl SqliteStorage {
    #[doc = "Counts a connection's watched scripts and attached transactions and reads its data revision."]
    #[doc = ""]
    #[doc = "Returns `None` when the connection does not exist."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors."]
    pub fn chain_archive_counts(
        &self,
        connection_id: ConnectionId,
    ) -> Result<Option<ChainArchiveCounts>, StorageError> {
        let connection = connection_blob(connection_id);
        self.connection
            .query_row(
                "SELECT \
                    (SELECT COUNT(*) FROM watched_scripts WHERE connection_id = ?1), \
                    (SELECT COUNT(*) FROM connection_transactions WHERE connection_id = ?1), \
                    data_revision \
                 FROM connections WHERE id = ?1",
                params![connection],
                |row| {
                    Ok(ChainArchiveCounts {
                        watched_scripts: row.get(0)?,
                        transactions: row.get(1)?,
                        data_revision: row.get(2)?,
                    })
                },
            )
            .optional()
            .map_err(|error| map_sql_error("counting chain archive rows", error))
    }
}
