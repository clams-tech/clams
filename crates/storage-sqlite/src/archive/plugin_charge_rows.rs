#![doc = r" Persists the ordered charge rows plugin fills and transfers share, and stamps a record whose charges alone changed."]

use clams_ledger::ConnectionId;
use rusqlite::{Transaction, params};

use crate::api::StorageError;
use crate::codec::{connection_blob, map_sql_error};

fn read_error(error: rusqlite::Error) -> StorageError {
    map_sql_error("reading stored plugin trade charges", error)
}

#[doc = r" One stored exact quantity: asset, mantissa and precision."]
#[derive(Clone, Eq, PartialEq)]
pub(super) struct QuantityColumns {
    pub(super) asset: [u8; 16],
    pub(super) amount: [u8; 16],
    pub(super) precision: u8,
}

#[doc = r" One stored `plugin_trade_charges` row of a fill or a transfer, in position order."]
#[derive(Clone, Eq, PartialEq)]
pub(super) struct ChargeColumns {
    pub(super) id: String,
    pub(super) kind: i64,
    pub(super) quantity: QuantityColumns,
}

fn existing_charges(
    transaction: &Transaction<'_>,
    connection: [u8; 16],
    provider_id: &[u8],
) -> Result<Vec<ChargeColumns>, StorageError> {
    let mut statement = transaction
        .prepare_cached(
            "SELECT charge_id, kind, asset, amount, precision FROM plugin_trade_charges \
             WHERE connection_id = ?1 AND provider_id = ?2 ORDER BY position",
        )
        .map_err(|error| map_sql_error("reading stored plugin trade charges", error))?;
    let mut rows = statement
        .query(params![connection, provider_id])
        .map_err(|error| map_sql_error("reading stored plugin trade charges", error))?;
    let mut stored = Vec::new();
    while let Some(row) = rows
        .next()
        .map_err(|error| map_sql_error("reading stored plugin trade charges", error))?
    {
        let asset_vec: Vec<u8> = row.get(2).map_err(read_error)?;
        let amount_vec: Vec<u8> = row.get(3).map_err(read_error)?;
        let asset: [u8; 16] = asset_vec.try_into().map_err(|found: Vec<u8>| {
            StorageError::Corruption(format!(
                "invalid plugin charge asset blob length {}",
                found.len()
            ))
        })?;
        let amount: [u8; 16] = amount_vec.try_into().map_err(|found: Vec<u8>| {
            StorageError::Corruption(format!(
                "invalid plugin charge amount blob length {}",
                found.len()
            ))
        })?;
        stored.push(ChargeColumns {
            id: row.get(0).map_err(read_error)?,
            kind: row.get(1).map_err(read_error)?,
            quantity: QuantityColumns {
                asset,
                amount,
                precision: row.get(4).map_err(read_error)?,
            },
        });
    }
    Ok(stored)
}

#[doc = r" Replaces the record's charge rows with `charges`, returning whether they changed."]
pub(super) fn replace_charges(
    transaction: &Transaction<'_>,
    connection: [u8; 16],
    provider_id: &[u8],
    charges: &[ChargeColumns],
) -> Result<bool, StorageError> {
    let previous = existing_charges(transaction, connection, provider_id)?;
    if previous == charges {
        return Ok(false);
    }
    transaction
        .prepare_cached(
            "DELETE FROM plugin_trade_charges WHERE connection_id = ?1 AND provider_id = ?2",
        )
        .and_then(|mut statement| statement.execute(params![connection, provider_id]))
        .map_err(|error| map_sql_error("clearing plugin trade charges", error))?;
    let mut insert = transaction
        .prepare_cached(
            "INSERT INTO plugin_trade_charges(connection_id, provider_id, position, charge_id, kind, asset, amount, precision) \
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        )
        .map_err(|error| map_sql_error("storing plugin trade charge", error))?;
    for (position, charge) in charges.iter().enumerate() {
        let pos = i64::try_from(position)
            .map_err(StorageError::invalid_because("charge position overflows"))?;
        insert
            .execute(params![
                connection,
                provider_id,
                pos,
                charge.id,
                charge.kind,
                charge.quantity.asset,
                charge.quantity.amount,
                charge.quantity.precision
            ])
            .map_err(|error| map_sql_error("storing plugin trade charge", error))?;
    }
    Ok(true)
}

#[doc = r" Stamps the record with `next_revision` when only its charges changed; returns the changed row count."]
pub(super) fn stamp_charges(
    transaction: &Transaction<'_>,
    (connection, provider_id, next_revision): ([u8; 16], &[u8], i64),
    changed_row: usize,
    changed_charges: bool,
) -> Result<usize, StorageError> {
    if changed_charges && changed_row == 0 {
        transaction
            .prepare_cached(
                "UPDATE plugin_records SET revision = ?3 WHERE connection_id = ?1 AND provider_id = ?2",
            )
            .and_then(|mut statement| statement.execute(params![connection, provider_id, next_revision]))
            .map_err(|error| map_sql_error("stamping plugin record charge revision", error))?;
        return Ok(1);
    }
    Ok(changed_row)
}

#[doc = r" Removes every charge row of the record."]
pub(super) fn delete_charges(
    transaction: &Transaction<'_>,
    connection: ConnectionId,
    provider_id: &str,
) -> Result<(), StorageError> {
    transaction
        .prepare_cached(
            "DELETE FROM plugin_trade_charges WHERE connection_id = ?1 AND provider_id = ?2",
        )
        .and_then(|mut statement| {
            statement.execute(params![connection_blob(connection), provider_id.as_bytes()])
        })
        .map(drop)
        .map_err(|error| map_sql_error("clearing plugin record charges", error))
}
