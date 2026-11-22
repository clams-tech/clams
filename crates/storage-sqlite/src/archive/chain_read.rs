#![doc = r" Reads of the chain archive: frontier, watched scripts, known rows and history."]

use std::collections::BTreeSet;

use crate::api::StorageError;
use bitcoin::{Network, Txid, hashes::Hash as _};
use clams_ledger::ConnectionId;
use rusqlite::{OptionalExtension as _, Row, params};

use super::chain_checkpoint::{
    ChainTip, ConnectionTransaction, Coverage, FrontierMember, FrontierUpdate,
    MAX_CHECKPOINT_ITEMS, StopReason, WatchedScript,
};
use super::limits::check_bound;
use crate::SqliteStorage;
use crate::codec::{connection_blob, map_sql_error};

#[doc = "Maximum rows returned by one page read."]
pub const MAX_PAGE_ROWS: usize = 10_000;

#[doc = "A connection's stored scan frontier."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StoredFrontier {
    #[doc = "Per-member resume points, tip, coverage and stop reason."]
    pub frontier: FrontierUpdate,
    #[doc = "Time the scan last reached a complete answer, in Unix seconds."]
    pub completed_at: Option<u64>,
}

#[doc = "Block coordinates joined to a visited transaction."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HistoryBlock {
    #[doc = "Block hash as stored."]
    pub hash: [u8; 32],
    #[doc = "Block time in Unix seconds."]
    pub time: u32,
}

#[doc = "One confirmed transaction of a connection, with its bytes and block coordinates."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HistoryEntry {
    #[doc = "Transaction identifier."]
    pub txid: Txid,
    #[doc = "Confirmation height."]
    pub height: u32,
    #[doc = "Block coordinates, absent when no header row exists for the height."]
    pub block: Option<HistoryBlock>,
    #[doc = "Consensus bytes."]
    pub bytes: Vec<u8>,
}

fn corrupt(what: &str) -> StorageError {
    StorageError::Corruption(format!("stored {what} is malformed"))
}

fn out_of_range(what: &'static str) -> impl FnOnce(std::num::TryFromIntError) -> StorageError {
    StorageError::corrupt_because(format!("stored {what} is out of range"))
}

fn read_txid(row: &Row<'_>, index: usize) -> Result<Txid, StorageError> {
    let bytes: [u8; 32] = row
        .get(index)
        .map_err(|error| map_sql_error("reading transaction id", error))?;
    Ok(Txid::from_byte_array(bytes))
}

fn read_u32(row: &Row<'_>, index: usize, what: &'static str) -> Result<u32, StorageError> {
    row.get(index)
        .map_err(|error| map_sql_error("reading chain archive", error))
        .and_then(|value: i64| u32::try_from(value).map_err(out_of_range(what)))
}

pub(super) fn page_limit(limit: usize) -> Result<i64, StorageError> {
    if limit == 0 {
        return Err(StorageError::InvalidInput(
            "archive page limit must be positive".to_owned(),
        ));
    }
    check_bound("archive page rows", MAX_PAGE_ROWS, limit)?;
    i64::try_from(limit).map_err(out_of_range("page limit"))
}

pub(super) fn lookup_bound(actual: usize) -> Result<(), StorageError> {
    check_bound("archive lookup keys", MAX_CHECKPOINT_ITEMS, actual)
}

impl SqliteStorage {
    #[doc = "Reads the consensus bytes of a stored chain transaction."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors."]
    pub fn chain_transaction_bytes(
        &self,
        network: bitcoin::Network,
        txid: Txid,
    ) -> Result<Option<Vec<u8>>, StorageError> {
        chain_bytes(&self.connection, &network.to_string(), txid)
    }

    #[doc = "Loads a connection's scan frontier and member resume points, if any were stored."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors or malformed stored codes."]
    pub fn load_scan_frontier(
        &self,
        connection_id: ConnectionId,
    ) -> Result<Option<StoredFrontier>, StorageError> {
        let connection = connection_blob(connection_id);
        let header = self
            .connection
            .query_row(
                "SELECT tip_height, tip_hash, coverage, stop_reason, completed_at FROM scan_frontier WHERE connection_id = ?1",
                params![connection],
                |row| {
                    Ok((
                        row.get::<_, Option<u32>>(0)?,
                        row.get::<_, Option<[u8; 32]>>(1)?,
                        row.get::<_, i64>(2)?,
                        row.get::<_, i64>(3)?,
                        row.get::<_, Option<u64>>(4)?,
                    ))
                },
            )
            .optional()
            .map_err(|error| map_sql_error("reading scan frontier", error))?;
        let Some((height, hash, coverage, stop_reason, completed_at)) = header else {
            return Ok(None);
        };
        let tip = height
            .zip(hash)
            .map(|(height, hash)| ChainTip { height, hash });
        let frontier = FrontierUpdate {
            members: self.load_frontier_members(&connection)?,
            tip,
            coverage: Coverage::from_code(coverage).ok_or_else(|| corrupt("coverage"))?,
            stop_reason: StopReason::from_code(stop_reason)
                .ok_or_else(|| corrupt("stop reason"))?,
        };
        Ok(Some(StoredFrontier {
            frontier,
            completed_at,
        }))
    }

    fn load_frontier_members(
        &self,
        connection: &[u8; 16],
    ) -> Result<Vec<FrontierMember>, StorageError> {
        let mut statement = self
            .connection
            .prepare_cached(
                "SELECT member, next_index, unused_gap FROM scan_frontier_members WHERE connection_id = ?1 ORDER BY member",
            )
            .map_err(|error| map_sql_error("reading frontier members", error))?;
        let mut rows = statement
            .query(params![connection])
            .map_err(|error| map_sql_error("reading frontier members", error))?;
        let mut members = Vec::new();
        while let Some(row) = rows
            .next()
            .map_err(|error| map_sql_error("reading frontier members", error))?
        {
            members.push(FrontierMember {
                member: read_u32(row, 0, "frontier member")?,
                next_index: read_u32(row, 1, "frontier index")?,
                unused_gap: read_u32(row, 2, "frontier gap")?,
            });
        }
        Ok(members)
    }

    #[doc = "Reads up to `limit` watched scripts ordered by `(member, index)`, after `after` when given."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects a `limit` of zero or above [`MAX_PAGE_ROWS`]."]
    pub fn watched_scripts_page(
        &self,
        connection_id: ConnectionId,
        after: Option<(u32, u32)>,
        limit: usize,
    ) -> Result<Vec<WatchedScript>, StorageError> {
        self.scripts_page("watched_scripts", connection_id, after, limit)
    }

    pub(super) fn scripts_page(
        &self,
        table: &'static str,
        connection_id: ConnectionId,
        after: Option<(u32, u32)>,
        limit: usize,
    ) -> Result<Vec<WatchedScript>, StorageError> {
        let limit = page_limit(limit)?;
        let (member, index) = after.map_or((-1_i64, -1_i64), |(m, i)| (i64::from(m), i64::from(i)));
        let mut statement = self
            .connection
            .prepare_cached(&format!(
                "SELECT member, idx, script_hash, script, status FROM {table} \
                 WHERE connection_id = ?1 AND (member, idx) > (?2, ?3) ORDER BY member, idx LIMIT ?4"
            ))
            .map_err(|error| map_sql_error("reading watched scripts", error))?;
        let mut rows = statement
            .query(params![
                connection_blob(connection_id),
                member,
                index,
                limit
            ])
            .map_err(|error| map_sql_error("reading watched scripts", error))?;
        let mut scripts = Vec::new();
        while let Some(row) = rows
            .next()
            .map_err(|error| map_sql_error("reading watched scripts", error))?
        {
            scripts.push(WatchedScript {
                member: read_u32(row, 0, "watched member")?,
                index: read_u32(row, 1, "watched index")?,
                script_hash: row
                    .get(2)
                    .map_err(|error| map_sql_error("reading watched scripts", error))?,
                script: row
                    .get(3)
                    .map_err(|error| map_sql_error("reading watched scripts", error))?,
                status: row
                    .get(4)
                    .map_err(|error| map_sql_error("reading watched scripts", error))?,
            });
        }
        Ok(scripts)
    }

    #[doc = "Returns which of `txids` already have stored bytes for `network`."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects more keys than a checkpoint may carry."]
    pub fn known_chain_transactions(
        &self,
        network: Network,
        txids: &[Txid],
    ) -> Result<BTreeSet<Txid>, StorageError> {
        lookup_bound(txids.len())?;
        let mut statement = self
            .connection
            .prepare_cached("SELECT 1 FROM chain_transactions WHERE network = ?1 AND txid = ?2")
            .map_err(|error| map_sql_error("looking up chain transactions", error))?;
        let network = network.to_string();
        let mut known = BTreeSet::new();
        for txid in txids {
            let found = statement
                .exists(params![network, txid.to_byte_array()])
                .map_err(|error| map_sql_error("looking up chain transactions", error))?;
            if found {
                known.insert(*txid);
            }
        }
        Ok(known)
    }

    #[doc = "Returns which of `heights` already have a stored header row for `network`."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects more keys than a checkpoint may carry."]
    pub fn known_chain_heights(
        &self,
        network: Network,
        heights: &[u32],
    ) -> Result<BTreeSet<u32>, StorageError> {
        lookup_bound(heights.len())?;
        let mut statement = self
            .connection
            .prepare_cached("SELECT 1 FROM chain_headers WHERE network = ?1 AND height = ?2")
            .map_err(|error| map_sql_error("looking up chain headers", error))?;
        let network = network.to_string();
        let mut known = BTreeSet::new();
        for height in heights {
            let found = statement
                .exists(params![network, height])
                .map_err(|error| map_sql_error("looking up chain headers", error))?;
            if found {
                known.insert(*height);
            }
        }
        Ok(known)
    }

    #[doc = "Reads up to `limit` of a connection's transactions with stored heights, ordered by txid bytes."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects a `limit` of zero or above [`MAX_PAGE_ROWS`]."]
    pub fn connection_transactions_page(
        &self,
        connection_id: ConnectionId,
        after: Option<Txid>,
        limit: usize,
    ) -> Result<Vec<ConnectionTransaction>, StorageError> {
        let limit = page_limit(limit)?;
        let after = after.map_or_else(Vec::new, |txid| txid.to_byte_array().to_vec());
        let mut statement = self
            .connection
            .prepare_cached(
                "SELECT txid, height FROM connection_transactions \
                 WHERE connection_id = ?1 AND txid > ?2 ORDER BY txid LIMIT ?3",
            )
            .map_err(|error| map_sql_error("reading connection transactions", error))?;
        let mut rows = statement
            .query(params![connection_blob(connection_id), after, limit])
            .map_err(|error| map_sql_error("reading connection transactions", error))?;
        let mut page = Vec::new();
        while let Some(row) = rows
            .next()
            .map_err(|error| map_sql_error("reading connection transactions", error))?
        {
            page.push(ConnectionTransaction {
                txid: read_txid(row, 0)?,
                height: read_u32(row, 1, "transaction height")?,
            });
        }
        Ok(page)
    }

    #[doc = "Streams a connection's confirmed transactions in `(height, txid)` order to `visit`."]
    #[doc = ""]
    #[doc = "Only one row is held at a time, so memory does not grow with history. A visitor error stops"]
    #[doc = "the walk and is returned."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails when an attached transaction has no stored bytes, or when `visit` fails."]
    pub fn visit_chain_history(
        &self,
        connection_id: ConnectionId,
        network: Network,
        mut visit: impl FnMut(HistoryEntry) -> Result<(), StorageError>,
    ) -> Result<(), StorageError> {
        let mut statement = self
            .connection
            .prepare_cached(
                "SELECT ct.txid, ct.height, COALESCE(h.hash, ct.statement_hash), COALESCE(h.time, ct.statement_time), t.tx \
                 FROM connection_transactions ct \
                 LEFT JOIN chain_transactions t ON t.network = ?2 AND t.txid = ct.txid \
                 LEFT JOIN chain_headers h ON h.network = ?2 AND h.height = ct.height \
                 WHERE ct.connection_id = ?1 ORDER BY ct.height, ct.txid",
            )
            .map_err(|error| map_sql_error("reading chain history", error))?;
        let mut rows = statement
            .query(params![connection_blob(connection_id), network.to_string()])
            .map_err(|error| map_sql_error("reading chain history", error))?;
        while let Some(row) = rows
            .next()
            .map_err(|error| map_sql_error("reading chain history", error))?
        {
            visit(read_history_entry(row)?)?;
        }
        Ok(())
    }
}

pub(super) fn read_history_entry(row: &Row<'_>) -> Result<HistoryEntry, StorageError> {
    let read_error = |error| map_sql_error("reading chain history", error);
    let bytes: Option<Vec<u8>> = row.get(4).map_err(read_error)?;
    let hash: Option<[u8; 32]> = row.get(2).map_err(read_error)?;
    let block = match hash {
        Some(hash) => Some(HistoryBlock {
            hash,
            time: read_u32(row, 3, "header time")?,
        }),
        None => None,
    };
    Ok(HistoryEntry {
        txid: read_txid(row, 0)?,
        height: read_u32(row, 1, "transaction height")?,
        block,
        bytes: bytes.ok_or_else(|| {
            StorageError::MissingDependency("attached transaction has no stored bytes".to_owned())
        })?,
    })
}

pub(crate) fn chain_bytes(
    connection: &rusqlite::Connection,
    network: &str,
    txid: Txid,
) -> Result<Option<Vec<u8>>, StorageError> {
    let read = |error| map_sql_error("reading chain transaction", error);
    connection
        .prepare_cached("SELECT tx FROM chain_transactions WHERE network = ?1 AND txid = ?2")
        .map_err(read)?
        .query_row(params![network, txid.to_byte_array()], |row| {
            row.get::<_, Vec<u8>>(0)
        })
        .optional()
        .map_err(read)
}
