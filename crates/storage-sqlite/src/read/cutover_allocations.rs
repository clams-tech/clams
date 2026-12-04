#![doc = "Reads stored cutover allocations, grouped by policy change and custody in application order."]

use clams_ledger::Timestamp;
use rusqlite::{Connection, Row, params};

use crate::codec::{decode_timestamp, map_sql_error};
use crate::read::lot_designations::decode_amount;
use crate::{
    SqliteReadView,
    api::{StorageError, cutover_allocations::CutoverAllocation, lot_designations::DesignatedLot},
};

const SELECT: &str = "SELECT effective_seconds,effective_nanos,custody_id,acquisition_lot_id,quantity_mantissa,quantity_precision FROM cutover_allocations";

fn error(error: rusqlite::Error) -> StorageError {
    map_sql_error("reading cutover allocations", error)
}

fn decode(row: &Row<'_>) -> Result<(Timestamp, String, DesignatedLot), StorageError> {
    let mantissa: Vec<u8> = row.get(4).map_err(error)?;
    let precision: i64 = row.get(5).map_err(error)?;
    Ok((
        decode_timestamp(
            row.get(0).map_err(error)?,
            row.get(1).map_err(error)?,
            "cutover allocation",
        )?,
        row.get(2).map_err(error)?,
        DesignatedLot {
            acquisition_lot_id: row.get(3).map_err(error)?,
            quantity: decode_amount(&mantissa, precision, "cutover allocation quantity")?,
        },
    ))
}

fn group(
    connection: &Connection,
    sql: &str,
    params: impl rusqlite::Params,
) -> Result<Vec<CutoverAllocation>, StorageError> {
    let mut statement = connection.prepare(sql).map_err(error)?;
    let mut rows = statement.query(params).map_err(error)?;
    let mut allocations: Vec<CutoverAllocation> = Vec::new();
    while let Some(row) = rows.next().map_err(error)? {
        let (effective_from, custody_id, lot) = decode(row)?;
        match allocations.last_mut() {
            Some(last)
                if last.effective_from == effective_from && last.custody_id == custody_id =>
            {
                last.lots.push(lot);
            }
            _ => allocations.push(CutoverAllocation {
                effective_from,
                custody_id,
                lots: vec![lot],
            }),
        }
    }
    Ok(allocations)
}

pub(crate) fn by_custody(
    connection: &Connection,
    effective_from: Timestamp,
    custody_id: &str,
) -> Result<Option<CutoverAllocation>, StorageError> {
    Ok(group(
        connection,
        &format!(
            "{SELECT} WHERE effective_seconds=?1 AND effective_nanos=?2 AND custody_id=?3 ORDER BY position"
        ),
        params![
            effective_from.timestamp(),
            effective_from.timestamp_subsec_nanos(),
            custody_id
        ],
    )?
    .pop())
}

impl SqliteReadView {
    #[doc = "Every stored cutover allocation, ordered by policy change instant, custody and position."]
    #[doc = "# Errors"]
    #[doc = "Returns invalid stored allocations or SQLite failures."]
    pub fn cutover_allocations(&self) -> Result<Vec<CutoverAllocation>, StorageError> {
        group(
            &self.connection,
            &format!("{SELECT} ORDER BY effective_seconds,effective_nanos,custody_id,position"),
            [],
        )
    }
}
