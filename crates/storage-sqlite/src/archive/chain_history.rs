#![doc = r" Paged chain history of a connection ordered by height and transaction."]

use crate::api::StorageError;
use bitcoin::{Network, Txid, hashes::Hash as _};
use clams_ledger::ConnectionId;
use rusqlite::params;

use super::chain_read::{HistoryEntry, page_limit, read_history_entry};
use crate::SqliteStorage;
use crate::codec::{connection_blob, map_sql_error};

impl SqliteStorage {
    #[doc = "Reads up to `limit` confirmed transactions of a connection in `(height, txid)` order, after `after`."]
    #[doc = ""]
    #[doc = "Pages let a caller walk history through bounded buffers without holding a read open."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects a `limit` of zero or above [`MAX_PAGE_ROWS`](crate::MAX_PAGE_ROWS), and fails when an"]
    #[doc = "attached transaction has no stored bytes."]
    pub fn chain_history_page(
        &self,
        connection_id: ConnectionId,
        network: Network,
        after: Option<(u32, Txid)>,
        limit: usize,
    ) -> Result<Vec<HistoryEntry>, StorageError> {
        let limit = page_limit(limit)?;
        let (height, txid) = after.map_or((-1_i64, Vec::new()), |(height, txid)| {
            (i64::from(height), txid.to_byte_array().to_vec())
        });
        let mut statement = self
            .connection
            .prepare_cached(
                "SELECT ct.txid, ct.height, COALESCE(h.hash, ct.statement_hash), COALESCE(h.time, ct.statement_time), t.tx \
                 FROM connection_transactions ct \
                 LEFT JOIN chain_transactions t ON t.network = ?2 AND t.txid = ct.txid \
                 LEFT JOIN chain_headers h ON h.network = ?2 AND h.height = ct.height \
                 WHERE ct.connection_id = ?1 AND (ct.height, ct.txid) > (?3, ?4) \
                 ORDER BY ct.height, ct.txid LIMIT ?5",
            )
            .map_err(|error| map_sql_error("reading chain history page", error))?;
        let mut rows = statement
            .query(params![
                connection_blob(connection_id),
                network.to_string(),
                height,
                txid,
                limit
            ])
            .map_err(|error| map_sql_error("reading chain history page", error))?;
        let mut page = Vec::new();
        while let Some(row) = rows
            .next()
            .map_err(|error| map_sql_error("reading chain history page", error))?
        {
            page.push(read_history_entry(row)?);
        }
        Ok(page)
    }
}

impl SqliteStorage {
    #[doc = "Reads up to `limit` confirmed transactions of a connection stamped after `revision`, each with its stamp, in"]
    #[doc = "`(stamp, txid)` order after `after`."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects a `limit` of zero or above [`MAX_PAGE_ROWS`](crate::MAX_PAGE_ROWS), and fails when an"]
    #[doc = "attached transaction has no stored bytes."]
    pub fn chain_history_stamped_page(
        &self,
        connection_id: ConnectionId,
        network: Network,
        revision: u64,
        after: Option<(u64, Txid)>,
        limit: usize,
    ) -> Result<Vec<(u64, HistoryEntry)>, StorageError> {
        let limit = page_limit(limit)?;
        let (stamp, txid) = after
            .map_or((revision.saturating_add(1), Vec::new()), |(stamp, txid)| {
                (stamp, txid.to_byte_array().to_vec())
            });
        let mut statement = self
            .connection
            .prepare_cached(
                "SELECT ct.txid, ct.height, COALESCE(h.hash, ct.statement_hash), COALESCE(h.time, ct.statement_time), t.tx, ct.revision \
                 FROM connection_transactions ct \
                 LEFT JOIN chain_transactions t ON t.network = ?2 AND t.txid = ct.txid \
                 LEFT JOIN chain_headers h ON h.network = ?2 AND h.height = ct.height \
                 WHERE ct.connection_id = ?1 AND (ct.revision, ct.txid) > (?3, ?4) \
                 ORDER BY ct.revision, ct.txid LIMIT ?5",
            )
            .map_err(|error| map_sql_error("reading stamped chain history page", error))?;
        let mut rows = statement
            .query(params![
                connection_blob(connection_id),
                network.to_string(),
                stamp,
                txid,
                limit
            ])
            .map_err(|error| map_sql_error("reading stamped chain history page", error))?;
        let mut page = Vec::new();
        while let Some(row) = rows
            .next()
            .map_err(|error| map_sql_error("reading stamped chain history page", error))?
        {
            let stamp = row
                .get(5)
                .map_err(|error| map_sql_error("reading a chain history stamp", error))?;
            page.push((stamp, read_history_entry(row)?));
        }
        Ok(page)
    }

    #[doc = "Reads one confirmed transaction a connection holds, with its stored bytes and block."]
    #[doc = ""]
    #[doc = "Returns `None` when the connection's archive does not hold the transaction."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails when the attached transaction has no stored bytes."]
    pub fn connection_chain_transaction(
        &self,
        connection_id: ConnectionId,
        network: Network,
        txid: Txid,
    ) -> Result<Option<HistoryEntry>, StorageError> {
        let mut statement = self
            .connection
            .prepare_cached(
                "SELECT ct.txid, ct.height, COALESCE(h.hash, ct.statement_hash), COALESCE(h.time, ct.statement_time), t.tx \
                 FROM connection_transactions ct \
                 LEFT JOIN chain_transactions t ON t.network = ?2 AND t.txid = ct.txid \
                 LEFT JOIN chain_headers h ON h.network = ?2 AND h.height = ct.height \
                 WHERE ct.connection_id = ?1 AND ct.txid = ?3",
            )
            .map_err(|error| map_sql_error("reading connection transaction", error))?;
        let mut rows = statement
            .query(params![
                connection_blob(connection_id),
                network.to_string(),
                txid.to_byte_array().to_vec()
            ])
            .map_err(|error| map_sql_error("reading connection transaction", error))?;
        rows.next()
            .map_err(|error| map_sql_error("reading connection transaction", error))?
            .map(read_history_entry)
            .transpose()
    }

    #[doc = "Highest confirmation height stored in `connection_transactions` for `connection_id`, if any."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors or an out-of-range stored height."]
    pub fn max_connection_transaction_height(
        &self,
        connection_id: ConnectionId,
    ) -> Result<Option<u32>, StorageError> {
        let mut statement = self
            .connection
            .prepare_cached(
                "SELECT MAX(height) FROM connection_transactions WHERE connection_id = ?1",
            )
            .map_err(|error| {
                map_sql_error("reading highest connection transaction height", error)
            })?;
        let height: Option<i64> = statement
            .query_row(params![connection_blob(connection_id)], |row| row.get(0))
            .map_err(|error| {
                map_sql_error("reading highest connection transaction height", error)
            })?;
        height
            .map(|value| {
                u32::try_from(value).map_err(StorageError::corrupt_because(
                    "stored transaction height is out of range",
                ))
            })
            .transpose()
    }
}
