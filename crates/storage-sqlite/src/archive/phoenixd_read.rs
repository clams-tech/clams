#![doc = r" Paged reads of stored Phoenixd payments and cursors."]

use crate::api::StorageError;
use clams_ledger::ConnectionId;
use rusqlite::{OptionalExtension as _, Row, params};

use super::{
    keyed_page::{KeyedRows, read_keyed_one, read_keyed_page},
    phoenixd_checkpoint::{PhoenixdCursor, PhoenixdDirection, PhoenixdPayment, PhoenixdTraversal},
};
use crate::SqliteStorage;
use crate::codec::{connection_blob, map_sql_error};

const PAYMENT_SELECT: &str = "SELECT provider_id, direction, subtype, supported, payment_hash, amount_sat, fees_sat, \
     created_at, completed_at, record FROM phoenixd_payments";

#[doc = "Maximum payments one Phoenixd page read returns."]
pub const MAX_PHOENIXD_PAGE_ROWS: usize = 10_000;

fn corrupt(what: &str) -> StorageError {
    StorageError::Corruption(format!("stored Phoenixd {what} is malformed"))
}

fn read_error(error: rusqlite::Error) -> StorageError {
    map_sql_error("reading Phoenixd payments", error)
}

fn unsigned(row: &Row<'_>, index: usize) -> Result<u64, StorageError> {
    let value: i64 = row.get(index).map_err(read_error)?;
    u64::try_from(value).map_err(StorageError::corrupt_because(
        "stored Phoenixd number is out of range",
    ))
}

fn optional_unsigned(row: &Row<'_>, index: usize) -> Result<Option<u64>, StorageError> {
    let value: Option<i64> = row.get(index).map_err(read_error)?;
    value
        .map(|value| {
            u64::try_from(value).map_err(StorageError::corrupt_because(
                "stored Phoenixd number is out of range",
            ))
        })
        .transpose()
}

fn payment(row: &Row<'_>) -> Result<PhoenixdPayment, StorageError> {
    let code: i64 = row.get(1).map_err(read_error)?;
    Ok(PhoenixdPayment {
        provider_id: row.get(0).map_err(read_error)?,
        direction: PhoenixdDirection::from_code(code).ok_or_else(|| corrupt("direction"))?,
        subtype: row.get(2).map_err(read_error)?,
        supported: row.get(3).map_err(read_error)?,
        payment_hash: row.get(4).map_err(read_error)?,
        amount_sat: unsigned(row, 5)?,
        fees_sat: optional_unsigned(row, 6)?,
        created_at: unsigned(row, 7)?,
        completed_at: optional_unsigned(row, 8)?,
        record: row.get(9).map_err(read_error)?,
    })
}

impl SqliteStorage {
    #[doc = "Reads the stored cursor of one direction, if any sync has stored one."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors or a malformed stored cursor."]
    pub fn phoenixd_cursor(
        &self,
        connection_id: ConnectionId,
        direction: PhoenixdDirection,
    ) -> Result<Option<PhoenixdCursor>, StorageError> {
        let bytes: Option<Vec<u8>> = self
            .connection
            .query_row(
                "SELECT cursor FROM source_cursors WHERE connection_id = ?1 AND stream = ?2",
                params![connection_blob(connection_id), direction.stream()],
                |row| row.get(0),
            )
            .optional()
            .map_err(read_error)?;
        bytes
            .map(|bytes| {
                let array = <[u8; 8]>::try_from(bytes.as_slice()).map_err(
                    StorageError::corrupt_because("stored Phoenixd cursor is malformed"),
                )?;
                Ok(PhoenixdCursor {
                    direction,
                    completed_at: u64::from_be_bytes(array),
                })
            })
            .transpose()
    }

    #[doc = "Reads the unfinished traversal of one direction, if its last page was full."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors or a malformed stored traversal."]
    pub fn phoenixd_traversal(
        &self,
        connection_id: ConnectionId,
        direction: PhoenixdDirection,
    ) -> Result<Option<PhoenixdTraversal>, StorageError> {
        self.source_cursor(connection_id, direction.traversal_stream())?
            .map(|bytes| {
                PhoenixdTraversal::decode(&bytes).ok_or_else(|| corrupt("traversal position"))
            })
            .transpose()
    }

    #[doc = "Counts the connection's stored Phoenixd payments."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors."]
    pub fn phoenixd_payment_count(&self, connection_id: ConnectionId) -> Result<u64, StorageError> {
        let count: i64 = self
            .connection
            .query_row(
                "SELECT count(*) FROM phoenixd_payments WHERE connection_id = ?1",
                params![connection_blob(connection_id)],
                |row| row.get(0),
            )
            .map_err(read_error)?;
        u64::try_from(count).map_err(StorageError::corrupt_because(
            "stored Phoenixd count is out of range",
        ))
    }

    #[doc = "Reads up to `limit` of the connection's `rows` of payments, ordered by provider id, after `after` when given."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects a `limit` of zero or above [`MAX_PHOENIXD_PAGE_ROWS`]."]
    pub fn phoenixd_payments_page(
        &self,
        connection_id: ConnectionId,
        rows: KeyedRows,
        after: Option<&[u8]>,
        limit: usize,
    ) -> Result<Vec<PhoenixdPayment>, StorageError> {
        read_keyed_page(
            &self.connection,
            (PAYMENT_SELECT, rows),
            (connection_id, after, limit),
            MAX_PHOENIXD_PAGE_ROWS,
            payment,
        )
    }

    #[doc = "Reads the one payment with exactly this provider id, when stored."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors or a malformed stored row."]
    pub fn phoenixd_payment(
        &self,
        connection_id: ConnectionId,
        provider_id: &[u8],
    ) -> Result<Option<PhoenixdPayment>, StorageError> {
        read_keyed_one(
            &self.connection,
            PAYMENT_SELECT,
            (connection_id, provider_id),
            payment,
        )
    }
}
