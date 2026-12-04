#![doc = r" Paged reads of stored NWC transactions and cursors."]

use crate::api::StorageError;
use clams_ledger::ConnectionId;
use rusqlite::{Row, params};

use super::{
    keyed_page::{KeyedRows, KeyedTable},
    nwc_checkpoint::{
        MAX_NWC_CURSOR_IDS, NWC_BACKFILL_STREAM, NWC_STREAM, NwcBackfill, NwcCursor, NwcDirection,
        NwcState, NwcTransaction,
    },
};
use crate::SqliteStorage;
use crate::codec::{connection_blob, map_sql_error};
use crate::write::to_sql_u64;

const TRANSACTION_SELECT: &str = "SELECT provider_id, direction, state, payment_hash, amount_msat, fees_paid_msat, \
     created_at, settled_at, record FROM nwc_transactions";

#[doc = "Maximum transactions one NWC page read returns."]
pub const MAX_NWC_PAGE_ROWS: usize = 10_000;

const TRANSACTIONS: KeyedTable<NwcTransaction> = KeyedTable {
    select: TRANSACTION_SELECT,
    max_page: MAX_NWC_PAGE_ROWS,
    decode: transaction,
};

fn corrupt(what: &str) -> StorageError {
    StorageError::Corruption(format!("stored NWC {what} is malformed"))
}

fn read_error(error: rusqlite::Error) -> StorageError {
    map_sql_error("reading NWC transactions", error)
}

fn unsigned(value: i64) -> Result<u64, StorageError> {
    u64::try_from(value).map_err(StorageError::corrupt_because(
        "stored NWC number is out of range",
    ))
}

fn optional_unsigned(row: &Row<'_>, index: usize) -> Result<Option<u64>, StorageError> {
    let value: Option<i64> = row.get(index).map_err(read_error)?;
    value.map(unsigned).transpose()
}

fn transaction(row: &Row<'_>) -> Result<NwcTransaction, StorageError> {
    let direction: i64 = row.get(1).map_err(read_error)?;
    let state: i64 = row.get(2).map_err(read_error)?;
    let amount: i64 = row.get(4).map_err(read_error)?;
    let created: i64 = row.get(6).map_err(read_error)?;
    let raw_record: Vec<u8> = row.get(8).map_err(read_error)?;
    let (_, record_bytes) = clams_source::RecordEncoding::decode_tagged(&raw_record)
        .ok_or_else(|| corrupt("record encoding"))?;
    Ok(NwcTransaction {
        provider_id: row.get(0).map_err(read_error)?,
        direction: NwcDirection::from_code(direction).ok_or_else(|| corrupt("direction"))?,
        state: NwcState::from_code(state).ok_or_else(|| corrupt("state"))?,
        payment_hash: row.get(3).map_err(read_error)?,
        amount_msat: unsigned(amount)?,
        fees_paid_msat: optional_unsigned(row, 5)?,
        created_at: unsigned(created)?,
        settled_at: optional_unsigned(row, 7)?,
        record: record_bytes.to_vec(),
    })
}

fn decode_cursor(bytes: &[u8]) -> Result<NwcCursor, StorageError> {
    let (head, mut rest) = bytes.split_at_checked(8).ok_or_else(|| corrupt("cursor"))?;
    let created_at = u64::from_be_bytes(<[u8; 8]>::try_from(head).map_err(
        StorageError::corrupt_because("stored NWC cursor is malformed"),
    )?);
    let mut ids = Vec::new();
    while !rest.is_empty() {
        let (length, tail) = rest.split_at_checked(2).ok_or_else(|| corrupt("cursor"))?;
        let length = usize::from(u16::from_be_bytes(<[u8; 2]>::try_from(length).map_err(
            StorageError::corrupt_because("stored NWC cursor is malformed"),
        )?));
        let (id, tail) = tail
            .split_at_checked(length)
            .ok_or_else(|| corrupt("cursor"))?;
        ids.push(id.to_vec());
        rest = tail;
    }
    Ok(NwcCursor { created_at, ids })
}

#[doc = "Reads the network the NWC wallet last reported, or `None` before its first sync."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Fails on database errors or a malformed stored network."]
pub(crate) fn reported_network(
    connection: &rusqlite::Connection,
    connection_id: ConnectionId,
) -> Result<Option<clams_source::BitcoinNetwork>, StorageError> {
    super::source_network::stored_network(connection, connection_id)?
        .as_deref()
        .map(network_from_label)
        .transpose()
}

#[doc = "Parses a stored network label written by an NWC checkpoint."]
fn network_from_label(label: &str) -> Result<clams_source::BitcoinNetwork, StorageError> {
    use clams_source::BitcoinNetwork::{Bitcoin, Regtest, Signet, Testnet};
    [Bitcoin, Testnet, Signet, Regtest]
        .into_iter()
        .find(|network| network.label() == label)
        .ok_or_else(|| corrupt("network"))
}

impl SqliteStorage {
    #[doc = "Reads the network the NWC wallet last reported, or `None` before its first sync."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors or a malformed stored network."]
    pub fn nwc_network(
        &self,
        connection_id: ConnectionId,
    ) -> Result<Option<clams_source::BitcoinNetwork>, StorageError> {
        reported_network(&self.connection, connection_id)
    }

    #[doc = "Reads the stored cursor, if any sync has stored one."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors or a malformed stored cursor."]
    pub fn nwc_cursor(
        &self,
        connection_id: ConnectionId,
    ) -> Result<Option<NwcCursor>, StorageError> {
        let bytes = self.source_cursor(connection_id, NWC_STREAM)?;
        bytes.as_deref().map(decode_cursor).transpose()
    }

    #[doc = "Reads the progress of an interrupted newest-first pass, if one is stored."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors or malformed stored progress."]
    pub fn nwc_backfill(
        &self,
        connection_id: ConnectionId,
    ) -> Result<Option<NwcBackfill>, StorageError> {
        let bytes = self.source_cursor(connection_id, NWC_BACKFILL_STREAM)?;
        bytes
            .map(|bytes| {
                let array = <[u8; 24]>::try_from(bytes.as_slice()).map_err(
                    StorageError::corrupt_because("stored NWC backfill is malformed"),
                )?;
                let (newest, rest) = array.split_at(8);
                let (until, skip) = rest.split_at(8);
                let number = |part: &[u8]| {
                    <[u8; 8]>::try_from(part).map(u64::from_be_bytes).map_err(
                        StorageError::corrupt_because("stored NWC backfill is malformed"),
                    )
                };
                Ok(NwcBackfill {
                    newest: number(newest)?,
                    until: number(until)?,
                    skip: number(skip)?,
                })
            })
            .transpose()
    }

    #[doc = "Counts the connection's stored NWC transactions."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors."]
    pub fn nwc_transaction_count(&self, connection_id: ConnectionId) -> Result<u64, StorageError> {
        let count: i64 = self
            .connection
            .query_row(
                "SELECT count(*) FROM nwc_transactions WHERE connection_id = ?1",
                params![connection_blob(connection_id)],
                |row| row.get(0),
            )
            .map_err(read_error)?;
        unsigned(count)
    }

    #[doc = "Reads the oldest `created_at` among stored pending or accepted transactions, ignoring the ids in `rewritten`."]
    #[doc = ""]
    #[doc = "`rewritten` lists the ids a checkpoint about to commit overwrites, so a row the same commit settles does not hold the cursor back."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors."]
    pub fn nwc_oldest_open_created_at(
        &self,
        connection_id: ConnectionId,
        rewritten: &[Vec<u8>],
    ) -> Result<Option<u64>, StorageError> {
        let limit = i64::try_from(rewritten.len().saturating_add(1)).map_err(
            StorageError::invalid_because("NWC rewritten id count is out of range"),
        )?;
        let mut statement = self
            .connection
            .prepare_cached(
                "SELECT provider_id, created_at FROM nwc_transactions \
                 WHERE connection_id = ?1 AND state IN (0, 1) ORDER BY created_at LIMIT ?2",
            )
            .map_err(read_error)?;
        let mut rows = statement
            .query(params![connection_blob(connection_id), limit])
            .map_err(read_error)?;
        while let Some(row) = rows.next().map_err(read_error)? {
            let id: Vec<u8> = row.get(0).map_err(read_error)?;
            if !rewritten.contains(&id) {
                let created: i64 = row.get(1).map_err(read_error)?;
                return unsigned(created).map(Some);
            }
        }
        Ok(None)
    }

    #[doc = "Reads up to [`MAX_NWC_CURSOR_IDS`] ids of transactions stored at exactly `created_at` that are no longer pending or accepted."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors."]
    pub fn nwc_settled_ids_at(
        &self,
        connection_id: ConnectionId,
        created_at: u64,
    ) -> Result<Vec<Vec<u8>>, StorageError> {
        let created_at = to_sql_u64(created_at, "NWC creation time")?;
        let limit = i64::try_from(MAX_NWC_CURSOR_IDS).map_err(StorageError::invalid_because(
            "NWC cursor id limit is out of range",
        ))?;
        let mut statement = self
            .connection
            .prepare_cached(
                "SELECT provider_id FROM nwc_transactions \
                 WHERE connection_id = ?1 AND created_at = ?2 AND state NOT IN (0, 1) \
                 ORDER BY provider_id LIMIT ?3",
            )
            .map_err(read_error)?;
        let rows = statement
            .query_map(
                params![connection_blob(connection_id), created_at, limit],
                |row| row.get(0),
            )
            .map_err(read_error)?;
        rows.collect::<Result<Vec<Vec<u8>>, _>>()
            .map_err(read_error)
    }

    #[doc = "Reads up to `limit` of the connection's `rows` of transactions, ordered by provider id, after `after` when given."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects a `limit` of zero or above [`MAX_NWC_PAGE_ROWS`]."]
    pub fn nwc_transactions_page(
        &self,
        connection_id: ConnectionId,
        rows: KeyedRows,
        after: Option<&[u8]>,
        limit: usize,
    ) -> Result<Vec<NwcTransaction>, StorageError> {
        TRANSACTIONS.page(&self.connection, connection_id, rows, after, limit)
    }

    #[doc = "Reads the one transaction with exactly this provider id, when stored."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors or a malformed stored row."]
    pub fn nwc_transaction(
        &self,
        connection_id: ConnectionId,
        provider_id: &[u8],
    ) -> Result<Option<NwcTransaction>, StorageError> {
        TRANSACTIONS.one(&self.connection, connection_id, provider_id)
    }

    #[doc = "Reads all stored transactions matching `provider_ids` in a batched query, ordered by provider id."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects more ids than [`MAX_NWC_PAGE_ROWS`] or fails on database errors / malformed rows."]
    pub fn nwc_transactions_by_ids(
        &self,
        connection_id: ConnectionId,
        provider_ids: &[&[u8]],
    ) -> Result<Vec<NwcTransaction>, StorageError> {
        TRANSACTIONS.by_ids(&self.connection, connection_id, provider_ids)
    }
}
