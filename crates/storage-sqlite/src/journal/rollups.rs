#![doc = "Maintains `posting_daily_totals` in lockstep with every insert, delete, and reclassification on `postings`."]

use std::collections::{HashMap, hash_map::Entry};

use rusqlite::{Connection, OptionalExtension, params, types::ValueRef};

use crate::api::StorageError;
use crate::codec::map_sql_error;

#[doc = "Number of seconds in one UTC calendar day."]
pub(crate) const SECONDS_PER_DAY: i64 = 86_400;

#[doc = "UTC calendar day index (`floor(timestamp_seconds / 86400)`) used to bucket daily posting totals."]
#[must_use]
pub(crate) const fn day_utc(timestamp_seconds: i64) -> i64 {
    timestamp_seconds.div_euclid(SECONDS_PER_DAY)
}

#[doc = "Grouping key for one row of `posting_daily_totals`."]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct RollupKey {
    pub(crate) day_utc: i64,
    pub(crate) account_id: [u8; 16],
    pub(crate) instrument_key: i64,
    pub(crate) asset_id: [u8; 16],
    pub(crate) side: i64,
    pub(crate) precision: u8,
}

#[doc = "Adds `delta` into `totals[key]`, failing on 128-bit overflow."]
pub(crate) fn accumulate(
    totals: &mut HashMap<RollupKey, i128>,
    key: RollupKey,
    delta: i128,
) -> Result<(), StorageError> {
    match totals.entry(key) {
        Entry::Occupied(entry) => {
            let sum = entry.into_mut();
            *sum = sum.checked_add(delta).ok_or_else(|| {
                StorageError::Corruption("daily posting rollup overflows 128 bits".to_owned())
            })?;
        }
        Entry::Vacant(entry) => {
            entry.insert(delta);
        }
    }
    Ok(())
}

#[doc = "Inserts a freshly built map of non-zero daily totals into an empty `posting_daily_totals` table."]
pub(crate) fn insert_fresh(
    connection: &Connection,
    totals: &HashMap<RollupKey, i128>,
) -> Result<(), StorageError> {
    let mut rows: Vec<(RollupKey, i128)> = totals
        .iter()
        .filter(|(_, value)| **value != 0)
        .map(|(key, value)| (*key, *value))
        .collect();
    rows.sort_unstable_by_key(|(key, _)| *key);
    let mut insert = connection
        .prepare_cached(
            "INSERT INTO posting_daily_totals(day_utc,account_id,instrument_key,asset_id,side,precision,amount_mantissa) VALUES(?1,?2,?3,?4,?5,?6,?7)",
        )
        .map_err(|error| map_sql_error("preparing daily rollup insert", error))?;
    for (key, amount) in rows {
        insert
            .execute(params![
                key.day_utc,
                key.account_id.as_slice(),
                key.instrument_key,
                key.asset_id.as_slice(),
                key.side,
                i64::from(key.precision),
                amount.to_be_bytes().as_slice(),
            ])
            .map_err(|error| map_sql_error("writing daily posting rollup", error))?;
    }
    Ok(())
}

#[doc = "Applies signed deltas to `posting_daily_totals`, deleting rows whose total returns to zero."]
pub(crate) fn apply_deltas(
    connection: &Connection,
    deltas: &HashMap<RollupKey, i128>,
) -> Result<(), StorageError> {
    if deltas.is_empty() {
        return Ok(());
    }
    let mut select = connection
        .prepare_cached(
            "SELECT amount_mantissa FROM posting_daily_totals WHERE day_utc=?1 AND account_id=?2 AND instrument_key=?3 AND asset_id=?4 AND side=?5 AND precision=?6",
        )
        .map_err(|error| map_sql_error("preparing daily rollup read", error))?;
    let mut upsert = connection
        .prepare_cached(
            "INSERT INTO posting_daily_totals(day_utc,account_id,instrument_key,asset_id,side,precision,amount_mantissa) VALUES(?1,?2,?3,?4,?5,?6,?7) \
             ON CONFLICT(day_utc,account_id,instrument_key,asset_id,side,precision) DO UPDATE SET amount_mantissa=excluded.amount_mantissa",
        )
        .map_err(|error| map_sql_error("preparing daily rollup upsert", error))?;
    let mut delete = connection
        .prepare_cached(
            "DELETE FROM posting_daily_totals WHERE day_utc=?1 AND account_id=?2 AND instrument_key=?3 AND asset_id=?4 AND side=?5 AND precision=?6",
        )
        .map_err(|error| map_sql_error("preparing daily rollup delete", error))?;
    for (&key, &delta) in deltas {
        if delta == 0 {
            continue;
        }
        let existing: Option<[u8; 16]> = select
            .query_row(
                params![
                    key.day_utc,
                    key.account_id.as_slice(),
                    key.instrument_key,
                    key.asset_id.as_slice(),
                    key.side,
                    i64::from(key.precision),
                ],
                |row| {
                    let bytes = row.get_ref(0)?.as_blob()?;
                    <[u8; 16]>::try_from(bytes).map_err(|error| {
                        rusqlite::Error::FromSqlConversionFailure(
                            0,
                            rusqlite::types::Type::Blob,
                            Box::new(error),
                        )
                    })
                },
            )
            .optional()
            .map_err(|error| map_sql_error("reading daily posting rollup", error))?;
        let current = existing.map_or(0_i128, i128::from_be_bytes);
        let updated = current.checked_add(delta).ok_or_else(|| {
            StorageError::Corruption("daily posting rollup overflows 128 bits".to_owned())
        })?;
        if updated == 0 {
            delete
                .execute(params![
                    key.day_utc,
                    key.account_id.as_slice(),
                    key.instrument_key,
                    key.asset_id.as_slice(),
                    key.side,
                    i64::from(key.precision),
                ])
                .map_err(|error| map_sql_error("deleting zero daily posting rollup", error))?;
        } else {
            upsert
                .execute(params![
                    key.day_utc,
                    key.account_id.as_slice(),
                    key.instrument_key,
                    key.asset_id.as_slice(),
                    key.side,
                    i64::from(key.precision),
                    updated.to_be_bytes().as_slice(),
                ])
                .map_err(|error| map_sql_error("updating daily posting rollup", error))?;
        }
    }
    Ok(())
}

#[doc = "Subtracts all postings belonging to `dirty_journals` from `posting_daily_totals` before deletion."]
pub(crate) fn subtract_dirty_journals(connection: &Connection) -> Result<(), StorageError> {
    let mut statement = connection
        .prepare_cached(
            "SELECT j.timestamp_seconds,p.account_id,p.instrument_key,p.asset_id,p.side,p.precision,p.amount_mantissa \
             FROM dirty_journals d \
             JOIN journals j ON j.journal_key=d.journal_key \
             JOIN postings p ON p.journal_key=d.journal_key",
        )
        .map_err(|error| map_sql_error("reading dirty postings for rollup subtraction", error))?;
    let mut rows = statement
        .query([])
        .map_err(|error| map_sql_error("querying dirty postings for rollup subtraction", error))?;
    let mut deltas = HashMap::new();
    while let Some(row) = rows
        .next()
        .map_err(|error| map_sql_error("reading dirty posting row", error))?
    {
        let (key, mantissa) = decode_rollup_row(row)?;
        let negated = mantissa.checked_neg().ok_or_else(|| {
            StorageError::Corruption("negated posting amount overflows 128 bits".to_owned())
        })?;
        accumulate(&mut deltas, key, negated)?;
    }
    apply_deltas(connection, &deltas)
}

#[doc = "Moves one reclassified posting from its stored account to `new_account` in `posting_daily_totals`."]
pub(crate) fn reclassify_posting(
    connection: &Connection,
    journal_id: &str,
    line_id: &str,
    new_account: [u8; 16],
) -> Result<(), StorageError> {
    let mut statement = connection
        .prepare_cached(
            "SELECT j.timestamp_seconds,p.account_id,p.instrument_key,p.asset_id,p.side,p.precision,p.amount_mantissa \
             FROM journals j \
             JOIN postings p ON p.journal_key=j.journal_key \
             JOIN posting_lines l ON l.line_key=p.line_key \
             WHERE j.journal_id=?1 AND l.line_id=?2",
        )
        .map_err(|error| map_sql_error("preparing reclassified posting read", error))?;
    let mut rows = statement
        .query(params![journal_id, line_id])
        .map_err(|error| map_sql_error("reading reclassified posting", error))?;
    let mut deltas = HashMap::new();
    while let Some(row) = rows
        .next()
        .map_err(|error| map_sql_error("stepping reclassified posting", error))?
    {
        let (old_key, mantissa) = decode_rollup_row(row)?;
        if old_key.account_id == new_account {
            continue;
        }
        let negated = mantissa.checked_neg().ok_or_else(|| {
            StorageError::Corruption("negated posting amount overflows 128 bits".to_owned())
        })?;
        accumulate(&mut deltas, old_key, negated)?;
        let new_key = RollupKey {
            account_id: new_account,
            ..old_key
        };
        accumulate(&mut deltas, new_key, mantissa)?;
    }
    apply_deltas(connection, &deltas)
}

fn decode_rollup_row(row: &rusqlite::Row<'_>) -> Result<(RollupKey, i128), StorageError> {
    let ts: i64 = row
        .get(0)
        .map_err(|error| map_sql_error("reading rollup timestamp", error))?;
    let account_id = blob16(row.get_ref(1), "rollup account")?;
    let instrument_key: i64 = row
        .get(2)
        .map_err(|error| map_sql_error("reading rollup instrument", error))?;
    let asset_id = blob16(row.get_ref(3), "rollup asset")?;
    let side: i64 = row
        .get(4)
        .map_err(|error| map_sql_error("reading rollup side", error))?;
    let precision_i64: i64 = row
        .get(5)
        .map_err(|error| map_sql_error("reading rollup precision", error))?;
    let precision = u8::try_from(precision_i64).map_err(|error| {
        StorageError::Corruption(format!("rollup precision is invalid: {error}"))
    })?;
    let mantissa = i128::from_be_bytes(blob16(row.get_ref(6), "rollup amount")?);
    Ok((
        RollupKey {
            day_utc: day_utc(ts),
            account_id,
            instrument_key,
            asset_id,
            side,
            precision,
        },
        mantissa,
    ))
}

fn blob16(value: rusqlite::Result<ValueRef<'_>>, field: &str) -> Result<[u8; 16], StorageError> {
    let bytes = value
        .and_then(|value| value.as_blob().map_err(Into::into))
        .map_err(|error| map_sql_error("reading rollup blob column", error))?;
    <[u8; 16]>::try_from(bytes).map_err(|error| {
        StorageError::Corruption(format!("{field} must be exactly 16 bytes: {error}"))
    })
}
