#![doc = "The one write transaction of a journal process: every write unit inside it joins as a savepoint."]

use crate::api::StorageError;

use crate::SqliteStorage;
use crate::codec::map_sql_error;

impl SqliteStorage {
    #[doc = "Opens the process transaction. Until it ends, movement writes and the journal and generation writes"]
    #[doc = "are part of it, so nothing is visible to other connections before `commit_process`."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails when a transaction is already open or the write lock cannot be taken."]
    pub fn begin_process(&mut self) -> Result<(), StorageError> {
        self.connection
            .execute_batch("BEGIN IMMEDIATE")
            .map_err(|error| map_sql_error("beginning the process transaction", error))
    }

    #[doc = "Begins a full journal rebuild transaction with foreign-key enforcement suspended for bulk"]
    #[doc = "table clearing and journal/posting insertion. [`commit_process`](Self::commit_process) and"]
    #[doc = "[`rollback_process`](Self::rollback_process) always restore `PRAGMA foreign_keys = ON`."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails when the pragma or transaction start fails."]
    pub fn begin_full_process(&mut self) -> Result<(), StorageError> {
        self.connection
            .execute_batch("PRAGMA foreign_keys = OFF")
            .map_err(|error| map_sql_error("suspending foreign keys for full rebuild", error))?;
        if let Err(error) = self.connection.execute_batch("BEGIN IMMEDIATE") {
            self.connection
                .execute_batch("PRAGMA foreign_keys = ON")
                .map_err(|restore| {
                    map_sql_error("restoring foreign keys after failed begin", restore)
                })?;
            return Err(map_sql_error(
                "beginning the full process transaction",
                error,
            ));
        }
        Ok(())
    }

    #[doc = "Commits everything written since `begin_process` at once and checkpoints the WAL."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails when the commit fails; the transaction stays open for `rollback_process`."]
    pub fn commit_process(&mut self) -> Result<(), StorageError> {
        self.connection
            .execute_batch("COMMIT")
            .map_err(|error| map_sql_error("committing the process transaction", error))?;
        self.connection
            .execute_batch("PRAGMA foreign_keys = ON")
            .map_err(|error| map_sql_error("restoring foreign keys after process commit", error))?;
        self.connection
            .execute_batch("PRAGMA wal_checkpoint(PASSIVE)")
            .map_err(|error| map_sql_error("checkpointing the process WAL", error))
    }

    #[doc = "Discards everything written since `begin_process`, leaving the previous state intact."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails when the rollback fails."]
    pub fn rollback_process(&mut self) -> Result<(), StorageError> {
        if !self.connection.is_autocommit() {
            self.connection
                .execute_batch("ROLLBACK")
                .map_err(|error| map_sql_error("rolling back the process transaction", error))?;
        }
        self.connection
            .execute_batch("PRAGMA foreign_keys = ON")
            .map_err(|error| map_sql_error("restoring foreign keys after process rollback", error))
    }
}
