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
    #[doc = "Resolved third-party custody posting overlays retained for this read snapshot."]
    pub(crate) custody_overlays: std::cell::OnceCell<Vec<crate::custody::CustodyLineOverlay>>,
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
            custody_overlays: std::cell::OnceCell::new(),
            readers: std::sync::Arc::clone(readers),
        })
    }

    pub(crate) fn custody_overlays(
        &self,
    ) -> Result<&[crate::custody::CustodyLineOverlay], StorageError> {
        if let Some(overlays) = self.custody_overlays.get() {
            return Ok(overlays);
        }
        let evaluated = crate::custody::evaluate_connection_custody(&self.connection)?;
        Ok(self.custody_overlays.get_or_init(|| evaluated.overlays))
    }

    #[doc = "Reports whether stored metadata-review issues differ from the live metadata state."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns SQLite read or metadata decoding failures."]
    pub fn metadata_review_issues_need_refresh(&self) -> Result<bool, StorageError> {
        let operation = "reading stored metadata review issues";
        let mut statement = self
            .connection
            .prepare_cached(
                "SELECT issue_key, detail FROM issues WHERE code = ?1 ORDER BY issue_key",
            )
            .map_err(|error| map_sql_error(operation, error))?;
        let stored: Vec<(String, Vec<u8>)> = statement
            .query_map(
                rusqlite::params![crate::ISSUE_CODE_METADATA_REVIEW],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(|error| map_sql_error(operation, error))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| map_sql_error(operation, error))?;
        let expected: Vec<(String, Vec<u8>)> =
            crate::write::collect_metadata_review_issues(&self.connection)?
                .into_iter()
                .map(|item| (item.issue_key, item.detail))
                .collect();
        Ok(stored != expected)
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

mod connections;
mod event_metadata;
pub use event_metadata::extract_onchain_txid;
mod projections;
mod settings;
mod state;
pub(crate) use state::{connection_state_code, decode_connection_state};
mod hydration;
pub(crate) use hydration::{GENERATION_COLUMNS, row_generation};
