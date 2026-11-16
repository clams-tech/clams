#![doc = r" The repeatable read view over the data root and the row bounds its readers share."]

use std::path::Path;

use crate::api::{RootInfo, StorageError};
use rusqlite::Connection;

use crate::codec::map_sql_error;
use crate::{SqliteConfig, open_existing_connection, read_root};

pub(crate) mod cutover_allocations;
pub(crate) mod lot_designations;
pub(crate) mod transfer_links;

#[doc = r" A repeatable `SQLite` read transaction. It is intentionally not `Send`."]
pub struct SqliteReadView {
    pub(crate) connection: Connection,
    pub(crate) root: RootInfo,
    #[doc = "Resolved transfer links retained for the lifetime of this read snapshot."]
    pub(crate) links: std::cell::OnceCell<Vec<crate::api::transfer_links::ResolvedTransferLink>>,
    readers: std::sync::Arc<crate::reader_pool::ReaderPool>,
}

pub(crate) fn checked_page_rows(rows: u32) -> Result<usize, StorageError> {
    usize::try_from(rows).map_err(StorageError::invalid_because(
        "page row limit exceeds platform capacity",
    ))
}

#[doc = "SQL `LIMIT` for a page of `rows` plus the one lookahead row that proves more rows exist."]
pub(crate) fn fetch_limit(rows: u32) -> i64 {
    i64::from(rows).saturating_add(1)
}

impl SqliteReadView {
    pub(crate) fn open(
        path: &Path,
        config: SqliteConfig,
        readers: &std::sync::Arc<crate::reader_pool::ReaderPool>,
    ) -> Result<Self, StorageError> {
        let connection = match readers.take()? {
            Some(connection) => connection,
            None => open_existing_connection(path, config)?,
        };
        connection
            .execute_batch("BEGIN DEFERRED")
            .map_err(|error| map_sql_error("starting read view", error))?;
        let root = read_root(&connection)?;
        Ok(Self {
            connection,
            root,
            links: std::cell::OnceCell::new(),
            readers: std::sync::Arc::clone(readers),
        })
    }
}

impl Drop for SqliteReadView {
    fn drop(&mut self) {
        if self.connection.execute_batch("ROLLBACK").is_ok()
            && let Ok(spare) = Connection::open_in_memory()
        {
            let returned = std::mem::replace(&mut self.connection, spare);
            if let Err(error) = self.readers.put(returned) {
                drop(error);
            }
        }
    }
}

mod batch_keys;
mod connections;
mod event_metadata;
mod metadata;
mod projections;
mod state;
pub(crate) use state::{connection_state_code, decode_connection_state};
mod hydration;
pub(crate) use hydration::{GENERATION_COLUMNS, row_generation};
