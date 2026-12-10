#![doc = "Rollback deletion of one retained statement archive."]

use clams_ledger::ConnectionId;
use clams_storage_sqlite::api::statement::StatementDeleteOutcome;
use clams_storage_sqlite::api::{StorageError, WriteMode};

use crate::Engine;

impl Engine {
    #[doc = "Rolls back the newest statement archive on `connection` in a single write transaction."]
    #[doc = "[`WriteMode::DryRun`] validates and computes counts without persisting changes."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects missing connections, invalid archive IDs, non-rollbackable native-chain CSV"]
    #[doc = "imports (`onchain-csv-v1`, `liquid-csv-v1`), archives that are not the newest import"]
    #[doc = "on `connection`, and storage backend failures."]
    pub fn delete_statement_archive(
        &mut self,
        connection: ConnectionId,
        archive_id: &str,
        mode: WriteMode,
    ) -> Result<StatementDeleteOutcome, StorageError> {
        self.store
            .delete_statement_archive(connection, archive_id, mode)
    }
}
