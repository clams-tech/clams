#![doc = r" The one write transaction of a checkpoint and its root revision bump."]

use crate::api::StorageError;
use clams_ledger::ConnectionId;
use clams_ledger::Revision;
use rusqlite::{Connection, Transaction, params};

use crate::codec::{connection_blob, map_sql_error};
use crate::write::{begin_write, bump_revision, commit_traced};

#[doc = "What a Lightning checkpoint changed: record rows, then cursor rows. Both zero means nothing was committed."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CheckpointWrite {
    #[doc = "Rows changed in the record, wallet and snapshot tables."]
    pub records: usize,
    #[doc = "Cursor rows that changed."]
    pub cursors: usize,
}

#[doc = "One checkpoint transaction: begin, write, then bump the connection's `data_revision` and the root revision only when a row changed."]
pub(crate) struct CheckpointTransaction<'conn> {
    transaction: Transaction<'conn>,
    operation: &'static str,
    connection_id: ConnectionId,
    work_items: usize,
    progress_rows: usize,
}

impl<'conn> CheckpointTransaction<'conn> {
    #[doc = "Opens an immediate write transaction for `connection_id`."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails when the connection is not registered or the database cannot start a write."]
    pub(crate) fn begin(
        connection: &'conn mut Connection,
        operation: &'static str,
        connection_id: ConnectionId,
    ) -> Result<Self, StorageError> {
        let transaction = begin_write(connection, operation)?;
        let registered: bool = transaction
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM connections WHERE id = ?1)",
                params![connection_blob(connection_id)],
                |row| row.get(0),
            )
            .map_err(|error| map_sql_error(operation, error))?;
        if !registered {
            return Err(StorageError::MissingDependency(
                "connection is not registered".to_owned(),
            ));
        }
        Ok(Self {
            transaction,
            operation,
            connection_id,
            work_items: 0,
            progress_rows: 0,
        })
    }

    #[doc = "The open transaction, for the checkpoint writer's statements."]
    pub(crate) const fn transaction(&self) -> &Transaction<'conn> {
        &self.transaction
    }

    #[doc = "Counts rows the writer changed; a checkpoint that changed none commits nothing."]
    pub(crate) const fn record_rows(&mut self, rows: usize) {
        self.work_items = self.work_items.saturating_add(rows);
    }

    #[doc = "Counts rows that only record sync progress, such as a cursor whose position or read time moved."]
    #[doc = "They are committed but change no accounting data, so alone they advance no revision."]
    pub(crate) const fn record_progress_rows(&mut self, rows: usize) {
        self.progress_rows = self.progress_rows.saturating_add(rows);
    }

    #[doc = "Advances the connection and root revisions once and commits, returning the new revision."]
    #[doc = "When only progress rows changed, commits them and returns the unchanged root revision; when"]
    #[doc = "no row changed, rolls back and returns the unchanged root revision."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails when a revision cannot advance or SQLite refuses the commit; nothing is written."]
    pub(crate) fn commit(self) -> Result<Revision, StorageError> {
        if self.work_items == 0 {
            let current: u64 = self
                .transaction
                .query_row(
                    "SELECT data_revision FROM root_state WHERE singleton = 1",
                    [],
                    |row| row.get(0),
                )
                .map_err(|error| map_sql_error("reading root revision", error))?;
            if self.progress_rows == 0 {
                self.transaction
                    .rollback()
                    .map_err(|error| map_sql_error(self.operation, error))?;
            } else {
                commit_traced(self.transaction, self.progress_rows)
                    .map_err(|error| map_sql_error(self.operation, error))?;
            }
            return Ok(Revision(current));
        }
        self.transaction
            .execute(
                "UPDATE connections SET data_revision = data_revision + 1 WHERE id = ?1",
                params![connection_blob(self.connection_id)],
            )
            .map_err(|error| map_sql_error(self.operation, error))?;
        let revision = bump_revision(&self.transaction)?;
        commit_traced(
            self.transaction,
            self.work_items.saturating_add(self.progress_rows),
        )
        .map_err(|error| map_sql_error(self.operation, error))?;
        Ok(revision)
    }
}
