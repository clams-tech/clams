#![doc = "Replaces or removes one disposal leg's lot designation in one immediate transaction, rolling back dry runs."]

use rusqlite::params;

use super::{begin_write, bump_revision, to_sql_u64};
use crate::codec::map_sql_error;
use crate::read::lot_designations;
use crate::{
    SqliteStorage,
    api::{
        StorageError,
        lot_designations::{DesignatedLot, DesignationLeg, LotDesignation},
    },
};

impl SqliteStorage {
    #[doc = "Replaces the designation of its disposal leg and returns the one it replaced."]
    #[doc = "An identical designation, including its time, writes nothing; the same lots at a new time record that time."]
    #[doc = "A dry run executes the same transaction and rolls it back."]
    #[doc = "Whether the lots exist is checked when a report applies the designation."]
    #[doc = "# Errors"]
    #[doc = "Rejects empty, repeated or zero-quantity lots, revision overflow and SQLite failures without durable changes."]
    pub fn set_lot_designation(
        &mut self,
        designation: &LotDesignation,
        dry_run: bool,
    ) -> Result<Option<LotDesignation>, StorageError> {
        validate(designation)?;
        let transaction = begin_write(&mut self.connection, "setting lot designation")?;
        let previous =
            lot_designations::by_leg(&transaction, &designation.disposal_lot_id, designation.leg)?;
        if previous.as_ref() == Some(designation) {
            return Ok(previous);
        }
        delete(&transaction, &designation.disposal_lot_id, designation.leg)?;
        for (position, lot) in designation.lots.iter().enumerate() {
            transaction
                .execute(
                    "INSERT INTO lot_designations(disposal_lot_id,leg,position,acquisition_lot_id,quantity_msats,designated_seconds,designated_nanos) VALUES(?1,?2,?3,?4,?5,?6,?7)",
                    params![
                        designation.disposal_lot_id,
                        designation.leg.as_str(),
                        i64::try_from(position).map_err(StorageError::invalid_because("designation has too many lots"))?,
                        lot.acquisition_lot_id,
                        to_sql_u64(lot.quantity_msats, "designated quantity")?,
                        designation.designated_at.timestamp(),
                        designation.designated_at.timestamp_subsec_nanos(),
                    ],
                )
                .map_err(|error| map_sql_error("inserting lot designation", error))?;
        }
        finish(transaction, dry_run)?;
        Ok(previous)
    }

    #[doc = "Removes one disposal leg's designation and returns it, or absent when there was none."]
    #[doc = "A dry run executes the same transaction and rolls it back."]
    #[doc = "# Errors"]
    #[doc = "Returns revision overflow or SQLite failures without durable changes."]
    pub fn delete_lot_designation(
        &mut self,
        disposal_lot_id: &str,
        leg: DesignationLeg,
        dry_run: bool,
    ) -> Result<Option<LotDesignation>, StorageError> {
        let transaction = begin_write(&mut self.connection, "removing lot designation")?;
        let previous = lot_designations::by_leg(&transaction, disposal_lot_id, leg)?;
        if previous.is_none() {
            return Ok(None);
        }
        delete(&transaction, disposal_lot_id, leg)?;
        finish(transaction, dry_run)?;
        Ok(previous)
    }
}

fn validate(designation: &LotDesignation) -> Result<(), StorageError> {
    if designation.disposal_lot_id.is_empty() || designation.lots.is_empty() {
        return Err(StorageError::InvalidInput(
            "a lot designation names a disposal lot and at least one acquisition lot".to_owned(),
        ));
    }
    validate_lots(&designation.lots)
}

#[doc = "Rejects designated lots without an identity, with a zero quantity, or named twice."]
pub(super) fn validate_lots(lots: &[DesignatedLot]) -> Result<(), StorageError> {
    let reject = |reason: &str| Err(StorageError::InvalidInput(reason.to_owned()));
    for (index, lot) in lots.iter().enumerate() {
        if lot.acquisition_lot_id.is_empty() || lot.quantity_msats == 0 {
            return reject(
                "each designated acquisition lot has an identity and a positive quantity",
            );
        }
        if lots
            .iter()
            .take(index)
            .any(|other| other.acquisition_lot_id == lot.acquisition_lot_id)
        {
            return reject("each acquisition lot appears once in a designation");
        }
    }
    Ok(())
}

fn delete(
    transaction: &rusqlite::Transaction<'_>,
    disposal_lot_id: &str,
    leg: DesignationLeg,
) -> Result<(), StorageError> {
    transaction
        .execute(
            "DELETE FROM lot_designations WHERE disposal_lot_id=?1 AND leg=?2",
            params![disposal_lot_id, leg.as_str()],
        )
        .map(drop)
        .map_err(|error| map_sql_error("removing lot designation", error))
}

#[doc = "Bumps the data revision, then commits, or rolls back a dry run."]
pub(super) fn finish(
    transaction: rusqlite::Transaction<'_>,
    dry_run: bool,
) -> Result<(), StorageError> {
    bump_revision(&transaction)?;
    if dry_run {
        transaction.rollback()
    } else {
        transaction.commit()
    }
    .map_err(|error| map_sql_error("finishing lot designation transaction", error))
}
