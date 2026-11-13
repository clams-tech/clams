#![doc = r" Running totals of posting movements per balance key."]

use super::{BalanceArithmetic, BalanceError, MovementTotals, NetBalance};
use crate::{Amount, AssetId, EntrySide, JournalGroup};
use std::collections::{BTreeMap, BTreeSet, btree_map::Entry};

#[derive(Debug, Clone, Copy)]
pub(super) struct RunningTotals {
    pub(super) debits: Amount,
    pub(super) credits: Amount,
}

impl RunningTotals {
    pub(super) fn zero(asset_id: AssetId, precision: u8) -> Result<Self, BalanceError> {
        let zero = Amount::zero(precision).map_err(|source| BalanceError::Amount {
            asset_id,
            operation: BalanceArithmetic::Consolidation,
            source,
        })?;
        Ok(Self {
            debits: zero,
            credits: zero,
        })
    }

    pub(super) fn add_position(
        &mut self,
        position: NetBalance,
        asset_id: AssetId,
        debit_operation: BalanceArithmetic,
        credit_operation: BalanceArithmetic,
    ) -> Result<(), BalanceError> {
        match position.side() {
            Some(EntrySide::Debit) => add_amount(
                &mut self.debits,
                position.amount(),
                asset_id,
                debit_operation,
            ),
            Some(EntrySide::Credit) => add_amount(
                &mut self.credits,
                position.amount(),
                asset_id,
                credit_operation,
            ),
            None => Ok(()),
        }
    }

    pub(super) fn add_movements(
        &mut self,
        movements: MovementTotals,
        asset_id: AssetId,
        operation: BalanceArithmetic,
    ) -> Result<(), BalanceError> {
        add_amount(&mut self.debits, movements.debits, asset_id, operation)?;
        add_amount(&mut self.credits, movements.credits, asset_id, operation)
    }
}

pub(super) fn validate_unique_journals(groups: &[JournalGroup]) -> Result<(), BalanceError> {
    let mut ids = BTreeSet::new();
    for group in groups {
        if !ids.insert(group.id()) {
            return Err(BalanceError::DuplicateJournal(group.id().clone()));
        }
    }
    Ok(())
}

pub(super) fn require_asset_precision(
    precisions: &mut BTreeMap<AssetId, u8>,
    asset_id: AssetId,
    actual: u8,
) -> Result<(), BalanceError> {
    match precisions.entry(asset_id) {
        Entry::Vacant(entry) => {
            entry.insert(actual);
            Ok(())
        }
        Entry::Occupied(entry) if *entry.get() == actual => Ok(()),
        Entry::Occupied(entry) => Err(BalanceError::InconsistentPrecision {
            asset_id,
            expected: *entry.get(),
            actual,
        }),
    }
}

pub(super) fn running_totals(
    totals: &mut BTreeMap<AssetId, RunningTotals>,
    asset_id: AssetId,
    precision: u8,
) -> Result<&mut RunningTotals, BalanceError> {
    match totals.entry(asset_id) {
        Entry::Occupied(entry) => {
            let running = entry.into_mut();
            if running.debits.precision() != precision {
                return Err(BalanceError::InconsistentPrecision {
                    asset_id,
                    expected: running.debits.precision(),
                    actual: precision,
                });
            }
            Ok(running)
        }
        Entry::Vacant(entry) => Ok(entry.insert(RunningTotals::zero(asset_id, precision)?)),
    }
}

pub(super) fn add_amount(
    total: &mut Amount,
    amount: Amount,
    asset_id: AssetId,
    operation: BalanceArithmetic,
) -> Result<(), BalanceError> {
    *total = total
        .checked_add(amount)
        .map_err(|source| BalanceError::Amount {
            asset_id,
            operation,
            source,
        })?;
    Ok(())
}

pub(super) fn movement_totals(
    totals: RunningTotals,
    asset_id: AssetId,
    operation: BalanceArithmetic,
) -> Result<MovementTotals, BalanceError> {
    let net = NetBalance::from_totals(totals.debits, totals.credits).map_err(|source| {
        BalanceError::Amount {
            asset_id,
            operation,
            source,
        }
    })?;
    Ok(MovementTotals {
        debits: totals.debits,
        credits: totals.credits,
        net,
    })
}
