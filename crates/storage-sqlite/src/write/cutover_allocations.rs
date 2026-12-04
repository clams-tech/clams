#![doc = "Replaces or removes one custody's allocation at one gains policy change in one immediate transaction, rolling back dry runs."]

use clams_ledger::Timestamp;
use rusqlite::{Transaction, params};

use super::lot_designations::validate_lots;
use super::transaction::finish_data_write;
use crate::codec::{i128_blob, map_sql_error};
use crate::read::cutover_allocations;
use crate::{
    SqliteStorage,
    api::{StorageError, WriteMode, cutover_allocations::CutoverAllocation},
};

const FINISH_OPERATION: &str = "finishing cutover allocation transaction";

impl SqliteStorage {
    #[doc = "Replaces the allocation of its custody at its policy change and returns the one it replaced."]
    #[doc = "An identical allocation writes nothing. [`WriteMode::DryRun`] executes the same transaction and rolls it back."]
    #[doc = "Whether the lots are open and the custody holds them is checked when a report applies it."]
    #[doc = "# Errors"]
    #[doc = "Rejects an empty custody, empty, repeated or zero-quantity lots, revision overflow and SQLite failures without durable changes."]
    pub fn set_cutover_allocation(
        &mut self,
        allocation: &CutoverAllocation,
        mode: WriteMode,
    ) -> Result<Option<CutoverAllocation>, StorageError> {
        let dry_run = matches!(mode, WriteMode::DryRun);
        if allocation.custody_id.is_empty() || allocation.lots.is_empty() {
            return Err(StorageError::InvalidInput(
                "a cutover allocation names a custody and at least one acquisition lot".to_owned(),
            ));
        }
        validate_lots(&allocation.lots)?;
        let transaction = super::begin_write(&mut self.connection, "setting cutover allocation")?;
        let previous = cutover_allocations::by_custody(
            &transaction,
            allocation.effective_from,
            &allocation.custody_id,
        )?;
        if previous.as_ref() == Some(allocation) {
            return Ok(previous);
        }
        delete(
            &transaction,
            allocation.effective_from,
            &allocation.custody_id,
        )?;
        for (position, lot) in allocation.lots.iter().enumerate() {
            transaction
                .execute(
                    "INSERT INTO cutover_allocations(effective_seconds,effective_nanos,custody_id,position,acquisition_lot_id,quantity_mantissa,quantity_precision) VALUES(?1,?2,?3,?4,?5,?6,?7)",
                    params![
                        allocation.effective_from.timestamp(),
                        allocation.effective_from.timestamp_subsec_nanos(),
                        allocation.custody_id,
                        i64::try_from(position).map_err(StorageError::invalid_because("allocation has too many lots"))?,
                        lot.acquisition_lot_id,
                        i128_blob(lot.quantity.value().mantissa()),
                        i64::from(lot.quantity.precision()),
                    ],
                )
                .map_err(|error| map_sql_error("inserting cutover allocation", error))?;
        }
        finish_data_write(transaction, dry_run, FINISH_OPERATION)?;
        Ok(previous)
    }

    #[doc = "Removes one custody's allocation at one policy change and returns it, or absent when there was none."]
    #[doc = "[`WriteMode::DryRun`] executes the same transaction and rolls it back."]
    #[doc = "# Errors"]
    #[doc = "Returns revision overflow or SQLite failures without durable changes."]
    pub fn delete_cutover_allocation(
        &mut self,
        effective_from: Timestamp,
        custody_id: &str,
        mode: WriteMode,
    ) -> Result<Option<CutoverAllocation>, StorageError> {
        let dry_run = matches!(mode, WriteMode::DryRun);
        let transaction = super::begin_write(&mut self.connection, "removing cutover allocation")?;
        let previous = cutover_allocations::by_custody(&transaction, effective_from, custody_id)?;
        if previous.is_none() {
            return Ok(None);
        }
        delete(&transaction, effective_from, custody_id)?;
        finish_data_write(transaction, dry_run, FINISH_OPERATION)?;
        Ok(previous)
    }
}

fn delete(
    transaction: &Transaction<'_>,
    effective_from: Timestamp,
    custody_id: &str,
) -> Result<(), StorageError> {
    transaction
        .execute(
            "DELETE FROM cutover_allocations WHERE effective_seconds=?1 AND effective_nanos=?2 AND custody_id=?3",
            params![
                effective_from.timestamp(),
                effective_from.timestamp_subsec_nanos(),
                custody_id
            ],
        )
        .map(drop)
        .map_err(|error| map_sql_error("removing cutover allocation", error))
}
