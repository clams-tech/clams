#![doc = r" Keyed paging and lookups over archive tables keyed by connection and provider id."]

use crate::api::StorageError;
use clams_ledger::ConnectionId;
use rusqlite::{Connection, OptionalExtension as _, Row, params};

use super::limits::check_bound;
use crate::codec::{connection_blob, map_sql_error};

#[doc = "Which of a connection's rows a keyed page reads."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KeyedRows {
    #[doc = "Every row."]
    All,
    #[doc = "Only the rows that name no payment hash, read through the table's partial index of them."]
    Unhashed,
    #[doc = "Only the plugin records with a trade."]
    Trades,
    #[doc = "Only the plugin records with a transfer."]
    Transfers,
}

impl KeyedRows {
    const fn filter(self) -> &'static str {
        match self {
            Self::All => "",
            Self::Unhashed => "AND payment_hash IS NULL ",
            Self::Trades => "AND trade_settled_at IS NOT NULL ",
            Self::Transfers => "AND transfer_settled_at IS NOT NULL ",
        }
    }
}

#[doc = "Reads up to `limit` of one connection's `rows` of `select`, ordered by `provider_id`, after `after` when given."]
#[doc = ""]
#[doc = "`select` is the `SELECT .. FROM table` head; this adds the connection, row and cursor conditions."]
pub(super) fn read_keyed_page<T>(
    connection: &Connection,
    (select, rows): (&str, KeyedRows),
    request: (ConnectionId, Option<&[u8]>, usize),
    maximum: usize,
    decode: impl Fn(&Row<'_>) -> Result<T, StorageError>,
) -> Result<Vec<T>, StorageError> {
    let (connection_id, after, limit) = request;
    if limit == 0 {
        return Err(StorageError::InvalidInput(
            "archive page limit must be positive".to_owned(),
        ));
    }
    check_bound("archive page rows", maximum, limit)?;
    let limit = i64::try_from(limit).map_err(StorageError::invalid_because(
        "archive page limit is out of range",
    ))?;
    let read_error = |error| map_sql_error("reading archive rows", error);
    let mut statement = connection
        .prepare_cached(&format!(
            "{select} WHERE connection_id = ?1 {}AND provider_id > ?2 ORDER BY provider_id LIMIT ?3",
            rows.filter()
        ))
        .map_err(read_error)?;
    let mut rows = statement
        .query(params![
            connection_blob(connection_id),
            after.unwrap_or_default(),
            limit
        ])
        .map_err(read_error)?;
    let mut page = Vec::new();
    while let Some(row) = rows.next().map_err(read_error)? {
        page.push(decode(row)?);
    }
    Ok(page)
}

#[doc = "Reads the one row of `select` with exactly this connection and provider id, when stored."]
pub(super) fn read_keyed_one<T>(
    connection: &Connection,
    select: &str,
    (connection_id, provider_id): (ConnectionId, &[u8]),
    decode: impl Fn(&Row<'_>) -> Result<T, StorageError>,
) -> Result<Option<T>, StorageError> {
    let read_error = |error| map_sql_error("reading archive rows", error);
    connection
        .prepare_cached(&format!(
            "{select} WHERE connection_id = ?1 AND provider_id = ?2"
        ))
        .map_err(read_error)?
        .query_row(
            params![connection_blob(connection_id), provider_id],
            |row| Ok(decode(row)),
        )
        .optional()
        .map_err(read_error)?
        .transpose()
}
