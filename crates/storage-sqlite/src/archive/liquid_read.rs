#![doc = r" Reads of the Liquid archive: watched scripts, known transactions and history."]

use std::collections::BTreeSet;

use crate::api::StorageError;
use crate::api::archive::{LiquidArchiveState, LiquidArchivedHeader, LiquidHistoryRow};
use bitcoin::{Txid, hashes::Hash as _};
use clams_ledger::ConnectionId;
use rusqlite::{Connection, OptionalExtension as _, params};

use super::{
    chain_checkpoint::WatchedScript,
    chain_read::{lookup_bound, page_limit},
};
use crate::SqliteStorage;
use crate::codec::{connection_blob, map_sql_error};

impl SqliteStorage {
    #[doc = "Reads up to `limit` Liquid watched scripts ordered by `(member, index)`, after `after` when given."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects a `limit` of zero or above [`MAX_PAGE_ROWS`](crate::MAX_PAGE_ROWS)."]
    pub fn liquid_watched_scripts_page(
        &self,
        connection_id: ConnectionId,
        after: Option<(u32, u32)>,
        limit: usize,
    ) -> Result<Vec<WatchedScript>, StorageError> {
        self.scripts_page("liquid_watched_scripts", connection_id, after, limit)
    }

    #[doc = "Returns which of `txids` already have stored bytes for the Liquid `network`."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects more keys than a checkpoint may carry."]
    pub fn known_liquid_transactions(
        &self,
        network: &str,
        txids: &[Txid],
    ) -> Result<BTreeSet<Txid>, StorageError> {
        lookup_bound(txids.len())?;
        let mut statement = self
            .connection
            .prepare_cached("SELECT 1 FROM liquid_transactions WHERE network = ?1 AND txid = ?2")
            .map_err(|error| map_sql_error("looking up Liquid transactions", error))?;
        let mut known = BTreeSet::new();
        for txid in txids {
            let found = statement
                .exists(params![network, txid.to_byte_array()])
                .map_err(|error| map_sql_error("looking up Liquid transactions", error))?;
            if found {
                known.insert(*txid);
            }
        }
        Ok(known)
    }

    #[doc = "Returns which of `heights` already have a stored header row for the Liquid `network`."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects more keys than a checkpoint may carry."]
    pub fn known_liquid_heights(
        &self,
        network: &str,
        heights: &[u32],
    ) -> Result<BTreeSet<u32>, StorageError> {
        lookup_bound(heights.len())?;
        let mut statement = self
            .connection
            .prepare_cached("SELECT 1 FROM liquid_headers WHERE network = ?1 AND height = ?2")
            .map_err(|error| map_sql_error("looking up Liquid headers", error))?;
        let mut known = BTreeSet::new();
        for height in heights {
            let found = statement
                .exists(params![network, height])
                .map_err(|error| map_sql_error("looking up Liquid headers", error))?;
            if found {
                known.insert(*height);
            }
        }
        Ok(known)
    }
}

fn archive_state(
    connection: &Connection,
    connection_id: ConnectionId,
) -> Result<Option<LiquidArchiveState>, StorageError> {
    let row = connection
        .query_row(
            "SELECT c.data_revision, f.tip_height, f.coverage, f.completed_at \
             FROM connections c LEFT JOIN scan_frontier f ON f.connection_id = c.id WHERE c.id = ?1",
            params![connection_blob(connection_id)],
            |row| {
                Ok((
                    row.get::<_, u64>(0)?,
                    row.get::<_, Option<u32>>(1)?,
                    row.get::<_, Option<i64>>(2)?,
                    row.get::<_, Option<u64>>(3)?,
                ))
            },
        )
        .optional()
        .map_err(|error| map_sql_error("reading Liquid archive state", error))?;
    Ok(row.map(
        |(data_revision, tip_height, coverage, completed_at)| LiquidArchiveState {
            data_revision,
            tip_height,
            complete: coverage == Some(super::chain_checkpoint::Coverage::Complete.code()),
            completed_at,
        },
    ))
}

fn archive_history(
    connection: &Connection,
    connection_id: ConnectionId,
    after: Option<(u32, [u8; 32])>,
    limit: usize,
) -> Result<Vec<LiquidHistoryRow>, StorageError> {
    let limit = page_limit(limit)?;
    let (height, txid) = after.map_or((-1_i64, Vec::new()), |(height, txid)| {
        (i64::from(height), txid.to_vec())
    });
    let mut statement = connection
        .prepare_cached(
            "SELECT txid, height FROM connection_transactions \
             WHERE connection_id = ?1 AND (height, txid) > (?2, ?3) ORDER BY height, txid LIMIT ?4",
        )
        .map_err(|error| map_sql_error("reading Liquid history page", error))?;
    let rows = statement
        .query_map(
            params![connection_blob(connection_id), height, txid, limit],
            |row| {
                Ok(LiquidHistoryRow {
                    txid: row.get(0)?,
                    height: row.get(1)?,
                })
            },
        )
        .map_err(|error| map_sql_error("reading Liquid history page", error))?;
    rows.map(|row| row.map_err(|error| map_sql_error("reading Liquid history page", error)))
        .collect()
}

fn archive_transaction(
    connection: &Connection,
    network: &str,
    txid: [u8; 32],
) -> Result<Option<Vec<u8>>, StorageError> {
    connection
        .prepare_cached("SELECT tx FROM liquid_transactions WHERE network = ?1 AND txid = ?2")
        .and_then(|mut statement| {
            statement
                .query_row(params![network, txid], |row| row.get(0))
                .optional()
        })
        .map_err(|error| map_sql_error("reading Liquid transaction", error))
}

fn archive_header(
    connection: &Connection,
    network: &str,
    height: u32,
) -> Result<Option<LiquidArchivedHeader>, StorageError> {
    connection
        .prepare_cached("SELECT hash, time FROM liquid_headers WHERE network = ?1 AND height = ?2")
        .and_then(|mut statement| {
            statement
                .query_row(params![network, height], |row| {
                    Ok(LiquidArchivedHeader {
                        hash: row.get(0)?,
                        time: row.get(1)?,
                    })
                })
                .optional()
        })
        .map_err(|error| map_sql_error("reading Liquid header", error))
}

impl crate::SqliteReadView {
    #[doc = r" Returns a connection's `data_revision`, which advances with every archive checkpoint,"]
    #[doc = r" # Errors"]
    #[doc = r" Reports a missing dependency for an unknown connection and backend errors otherwise."]
    pub fn connection_data_revision(&self, connection: ConnectionId) -> Result<u64, StorageError> {
        self.connection
            .query_row(
                "SELECT data_revision FROM connections WHERE id = ?1",
                params![connection_blob(connection)],
                |row| row.get(0),
            )
            .optional()
            .map_err(|error| map_sql_error("reading connection data revision", error))?
            .ok_or_else(|| StorageError::MissingDependency("connection".into()))
    }

    #[doc = r" Returns where a Liquid connection's archive stands, or `None` for an unknown connection."]
    #[doc = r" # Errors"]
    #[doc = r" Fails when the backend cannot read the archive."]
    pub fn liquid_archive_state(
        &self,
        connection: ConnectionId,
    ) -> Result<Option<LiquidArchiveState>, StorageError> {
        archive_state(&self.connection, connection)
    }

    #[doc = r" Returns up to `limit` confirmed transactions ordered by `(height, txid)`, after `after`."]
    #[doc = r" # Errors"]
    #[doc = r" Rejects a zero or oversized `limit`."]
    pub fn liquid_archive_history(
        &self,
        connection: ConnectionId,
        after: Option<(u32, [u8; 32])>,
        limit: usize,
    ) -> Result<Vec<LiquidHistoryRow>, StorageError> {
        archive_history(&self.connection, connection, after, limit)
    }

    #[doc = r" Returns the stored transaction bytes for `txid` on the Liquid `network`."]
    #[doc = r" # Errors"]
    #[doc = r" Fails when the backend cannot read the archive."]
    pub fn liquid_archive_transaction(
        &self,
        network: &str,
        txid: [u8; 32],
    ) -> Result<Option<Vec<u8>>, StorageError> {
        archive_transaction(&self.connection, network, txid)
    }

    #[doc = "Reads Liquid transaction bytes only when the selected connection holds the transaction."]
    #[doc = "# Errors"]
    #[doc = "Returns archive read failures."]
    pub fn liquid_connection_transaction(
        &self,
        connection: ConnectionId,
        network: &str,
        txid: [u8; 32],
    ) -> Result<Option<Vec<u8>>, StorageError> {
        self.connection.query_row(
            "SELECT t.tx FROM connection_transactions ct JOIN liquid_transactions t ON t.txid=ct.txid \
             AND t.network=?2 WHERE ct.connection_id=?1 AND ct.txid=?3",
            params![connection_blob(connection), network, txid], |row| row.get(0)
        ).optional().map_err(|error| map_sql_error("reading connection Liquid transaction", error))
    }

    #[doc = r" Returns the stored block coordinates at `height` on the Liquid `network`."]
    #[doc = r" # Errors"]
    #[doc = r" Fails when the backend cannot read the archive."]
    pub fn liquid_archive_header(
        &self,
        network: &str,
        height: u32,
    ) -> Result<Option<LiquidArchivedHeader>, StorageError> {
        archive_header(&self.connection, network, height)
    }

    #[doc = r" Returns a connection's policy and revision, or `None` when none was ever set."]
    #[doc = r" # Errors"]
    #[doc = r" Reports corruption when the stored record cannot be decoded."]
    pub fn connection_policy(
        &self,
        connection: ConnectionId,
    ) -> Result<Option<crate::api::connection_policy::StoredConnectionPolicy>, StorageError> {
        super::connection_policy::read(&self.connection, connection)
    }
}

impl crate::SqliteReadView {
    #[doc = "Counts confirmed transactions attached to one Liquid connection."]
    #[doc = "# Errors"]
    #[doc = "Returns database errors."]
    pub fn liquid_archive_count(
        &self,
        connection: clams_ledger::ConnectionId,
    ) -> Result<u64, StorageError> {
        self.connection
            .query_row(
                "SELECT COUNT(*) FROM connection_transactions WHERE connection_id=?1",
                params![connection_blob(connection)],
                |row| row.get(0),
            )
            .map_err(|error| map_sql_error("counting Liquid history", error))
    }

    #[doc = "Reads attached confirmations for a bounded selected set of transaction identities."]
    #[doc = "# Errors"]
    #[doc = "Rejects oversized input and returns database errors."]
    pub fn liquid_archive_selected(
        &self,
        connection: clams_ledger::ConnectionId,
        txids: &[[u8; 32]],
    ) -> Result<Vec<LiquidHistoryRow>, StorageError> {
        lookup_bound(txids.len())?;
        let mut statement = self
            .connection
            .prepare_cached(
                "SELECT height FROM connection_transactions WHERE connection_id=?1 AND txid=?2",
            )
            .map_err(|error| map_sql_error("selecting Liquid history", error))?;
        let mut rows = Vec::new();
        for txid in txids {
            if let Some(height) = statement
                .query_row(params![connection_blob(connection), txid], |row| row.get(0))
                .optional()
                .map_err(|error| map_sql_error("selecting Liquid confirmation", error))?
            {
                rows.push(LiquidHistoryRow {
                    txid: *txid,
                    height,
                });
            }
        }
        Ok(rows)
    }

    #[doc = "Lists active Liquid connections with this transaction, in identity order."]
    #[doc = "# Errors"]
    #[doc = "Returns database or malformed connection identity errors."]
    pub fn liquid_transaction_connections(
        &self,
        txid: [u8; 32],
    ) -> Result<Vec<clams_ledger::ConnectionId>, StorageError> {
        let mut statement = self.connection.prepare_cached("SELECT c.id FROM connection_transactions t JOIN connections c ON c.id=t.connection_id WHERE t.txid=?1 AND c.kind='liquid-descriptor' AND c.state=1 ORDER BY c.id")
            .map_err(|error| map_sql_error("reading Liquid transaction connections",error))?;
        let rows = statement
            .query_map(params![txid], |row| row.get::<_, Vec<u8>>(0))
            .map_err(|error| map_sql_error("reading Liquid transaction connections", error))?;
        rows.map(|row| {
            crate::codec::decode_connection(
                &row.map_err(|error| {
                    map_sql_error("reading Liquid transaction connection", error)
                })?,
            )
        })
        .collect()
    }
}
