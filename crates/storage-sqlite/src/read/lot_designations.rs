#![doc = "Reads stored lot designations, grouped by disposal leg in consumption order."]

use rusqlite::{Connection, Row, params};

use clams_ledger::{Amount, Decimal, Timestamp};

use crate::codec::{decode_i128, decode_timestamp, map_sql_error};
use crate::{
    SqliteReadView,
    api::{
        StorageError,
        lot_designations::{DesignatedLot, DesignationLeg, LotDesignation},
    },
};

const SELECT: &str = "SELECT disposal_lot_id,leg,acquisition_lot_id,quantity_mantissa,quantity_precision,designated_seconds,designated_nanos FROM lot_designations";

fn error(error: rusqlite::Error) -> StorageError {
    map_sql_error("reading lot designations", error)
}

type Decoded = (String, DesignationLeg, DesignatedLot, Timestamp);

pub(crate) fn decode_amount(
    mantissa: &[u8],
    precision: i64,
    what: &'static str,
) -> Result<Amount, StorageError> {
    let mantissa = decode_i128(mantissa, what)?;
    let precision = u8::try_from(precision).map_err(StorageError::corrupt_because(
        "stored quantity precision is out of range",
    ))?;
    let decimal = Decimal::try_from_i128_with_scale(mantissa, u32::from(precision)).map_err(
        StorageError::corrupt_because("stored quantity is out of range"),
    )?;
    Amount::new(decimal, precision)
        .map_err(StorageError::corrupt_because("stored quantity is invalid"))
}

fn decode(row: &Row<'_>) -> Result<Decoded, StorageError> {
    let leg: String = row.get(1).map_err(error)?;
    let mantissa: Vec<u8> = row.get(3).map_err(error)?;
    let precision: i64 = row.get(4).map_err(error)?;
    Ok((
        row.get(0).map_err(error)?,
        DesignationLeg::decode(&leg).ok_or_else(|| {
            StorageError::Corruption(format!("lot designation leg {leg} is unknown"))
        })?,
        DesignatedLot {
            acquisition_lot_id: row.get(2).map_err(error)?,
            quantity: decode_amount(&mantissa, precision, "lot designation quantity")?,
        },
        decode_timestamp(
            row.get(5).map_err(error)?,
            row.get(6).map_err(error)?,
            "lot designation",
        )?,
    ))
}

fn collect(
    connection: &Connection,
    sql: &str,
    params: impl rusqlite::Params,
) -> Result<Vec<LotDesignation>, StorageError> {
    let mut statement = connection.prepare(sql).map_err(error)?;
    let mut rows = statement.query(params).map_err(error)?;
    let mut designations: Vec<LotDesignation> = Vec::new();
    while let Some(row) = rows.next().map_err(error)? {
        let (disposal_lot_id, leg, lot, designated_at) = decode(row)?;
        match designations.last_mut() {
            Some(last) if last.disposal_lot_id == disposal_lot_id && last.leg == leg => {
                last.lots.push(lot);
            }
            _ => designations.push(LotDesignation {
                disposal_lot_id,
                leg,
                lots: vec![lot],
                designated_at,
            }),
        }
    }
    Ok(designations)
}

pub(crate) fn by_leg(
    connection: &Connection,
    disposal_lot_id: &str,
    leg: DesignationLeg,
) -> Result<Option<LotDesignation>, StorageError> {
    Ok(collect(
        connection,
        &format!("{SELECT} WHERE disposal_lot_id=?1 AND leg=?2 ORDER BY position"),
        params![disposal_lot_id, leg.as_str()],
    )?
    .pop())
}

impl SqliteReadView {
    #[doc = "Every stored lot designation, ordered by disposal lot identity and leg."]
    #[doc = "# Errors"]
    #[doc = "Returns invalid stored designations or SQLite failures."]
    pub fn lot_designations(&self) -> Result<Vec<LotDesignation>, StorageError> {
        collect(
            &self.connection,
            &format!("{SELECT} ORDER BY disposal_lot_id,leg,position"),
            [],
        )
    }
}
