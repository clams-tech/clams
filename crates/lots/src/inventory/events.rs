#![doc = r" Acquisition, transfer and disposal applied to inventory."]

use super::{Inventory, add_totals, empty_totals};
use crate::{
    Acquisition, Basis, CustodyTransfer, Disposal, DisposalOutcome, LotError, LotSelection, OpenLot,
};

impl Inventory {
    #[doc = r" Adds an economic lot and its caller-asserted receiving custody position."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects invalid order, duplicate open identifiers, pool/basis mismatch,"]
    #[doc = r" resource limits or exact amount overflow. Failure changes no state."]
    pub fn acquire(&mut self, acquisition: Acquisition) -> Result<(), LotError> {
        self.validate_event(acquisition.pool(), acquisition.key())?;
        self.validate_acquisition(&acquisition)?;
        if self.lots.len() >= self.limits.max_open_lots() {
            return Err(LotError::OpenLotLimit);
        }
        if !self.positions.contains_key(acquisition.custody_id())
            && self.positions.len() >= self.limits.max_custody_positions()
        {
            return Err(LotError::CustodyLimit);
        }
        let custody_id = acquisition.custody_id().clone();
        let balance = self
            .custody_quantity(&custody_id)
            .checked_add(acquisition.quantity())?;
        let totals = add_totals(&self.totals, acquisition.quantity(), acquisition.basis())?;
        let key = acquisition.key().clone();
        let quantity = acquisition.quantity();
        let lot = OpenLot::try_new(acquisition, quantity)?;
        self.ids.insert(key.id().clone());
        self.insert_lot(lot);
        self.positions.insert(custody_id, balance);
        self.totals = totals;
        self.cursor = Some(key);
        Ok(())
    }

    #[doc = r" Moves custody between positions without selecting or changing economic lots."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects invalid order, pool mismatch, duplicate open identifiers,"]
    #[doc = r" insufficient source balance, custody limits or overflow. Failure is atomic."]
    pub fn transfer(&mut self, transfer: CustodyTransfer) -> Result<(), LotError> {
        self.validate_event(transfer.pool(), transfer.key())?;
        let source = self.custody_quantity(transfer.from());
        if source.value() < transfer.quantity().value() {
            return Err(LotError::InsufficientCustodyBalance);
        }
        let source = source.checked_sub(transfer.quantity())?;
        let destination = self
            .custody_quantity(transfer.to())
            .checked_add(transfer.quantity())?;

        if !self.positions.contains_key(transfer.to())
            && !source.value().is_zero()
            && self.positions.len() >= self.limits.max_custody_positions()
        {
            return Err(LotError::CustodyLimit);
        }
        self.set_custody(transfer.from().clone(), source);
        self.set_custody(transfer.to().clone(), destination);
        self.cursor = Some(transfer.into_key());
        Ok(())
    }

    #[doc = r" Selects owner-wide FIFO lots while debiting the specified custody position."]
    #[doc = r""]
    #[doc = r" Selected acquisition positions describe original receipt, not the physical"]
    #[doc = r" source of the disposed coins. Basis uses cumulative original-lot rounding."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects order, pool or duplicate identifier errors, insufficient inventory"]
    #[doc = r" or custody balance, selection bounds and arithmetic failure atomically."]
    pub fn dispose(&mut self, disposal: Disposal) -> Result<DisposalOutcome, LotError> {
        self.validate_event(disposal.pool(), disposal.key())?;
        if self.totals.quantity.value() < disposal.quantity().value() {
            return Err(LotError::InsufficientInventory);
        }
        let balance = self.custody_quantity(disposal.custody_id());
        if balance.value() < disposal.quantity().value() {
            return Err(LotError::InsufficientCustodyBalance);
        }
        let balance = balance.checked_sub(disposal.quantity())?;
        let mut prepared = self.prepare_consumption(disposal.quantity())?;
        let selections = std::mem::take(&mut prepared.selections);
        let selected_totals = prepared.selected_totals.clone();
        self.commit_consumption(prepared);
        self.set_custody(disposal.custody_id().clone(), balance);
        self.cursor = Some(disposal.key().clone());
        Ok(DisposalOutcome {
            scope: self.scope.clone(),
            disposal,
            selections,
            totals: selected_totals,
        })
    }
    pub(super) fn prepare_consumption(
        &self,
        quantity: clams_ledger::Amount,
    ) -> Result<PreparedConsumption, LotError> {
        if self.totals.quantity.value() < quantity.value() {
            return Err(LotError::InsufficientInventory);
        }
        let takes = self.select_takes(quantity)?;
        let mut selections = Vec::with_capacity(takes.len());
        let mut changes = Vec::with_capacity(takes.len());
        let mut selected_totals = empty_totals(&self.scope);
        for (key, lot, quantity) in takes {
            let after = lot.remaining_quantity().checked_sub(quantity)?;
            let updated = if after.value().is_zero() {
                None
            } else {
                Some(OpenLot::try_new(lot.acquisition().clone(), after)?)
            };
            let basis = selected_basis(lot, quantity)?;
            selected_totals = add_totals(&selected_totals, quantity, &basis)?;
            selections.push(LotSelection {
                acquisition: lot.acquisition().clone(),
                quantity,
                basis,
            });
            changes.push((key.clone(), updated));
        }
        let totals = crate::LotTotals {
            quantity: self.totals.quantity.checked_sub(selected_totals.quantity)?,
            known_basis: self
                .totals
                .known_basis
                .checked_sub(selected_totals.known_basis)?,
            unknown_basis_quantity: self
                .totals
                .unknown_basis_quantity
                .checked_sub(selected_totals.unknown_basis_quantity)?,
        };
        Ok(PreparedConsumption {
            changes,
            selections,
            selected_totals,
            totals,
        })
    }

    pub(super) fn commit_consumption(&mut self, prepared: PreparedConsumption) {
        for (key, updated) in prepared.changes {
            if let Some(lot) = updated {
                self.insert_lot(lot);
            } else {
                self.remove_lot(&key);
                self.ids.remove(key.id());
            }
        }
        self.totals = prepared.totals;
    }
}

pub(super) fn selected_basis(
    lot: &OpenLot,
    quantity: clams_ledger::Amount,
) -> Result<Basis, LotError> {
    match lot.acquisition().basis() {
        Basis::Unknown { reference } => Ok(Basis::Unknown {
            reference: reference.clone(),
        }),
        Basis::Known(original_basis) => {
            let original_quantity = lot.acquisition().quantity();
            let consumed = original_quantity.checked_sub(lot.remaining_quantity())?;
            let through = consumed.checked_add(quantity)?;
            let (before, _) =
                original_basis.split_proportional_floor(consumed, original_quantity)?;
            let (after, _) = original_basis.split_proportional_floor(through, original_quantity)?;
            Ok(Basis::Known(after.checked_sub(before)?))
        }
    }
}

pub(super) struct PreparedConsumption {
    pub(super) changes: Vec<(crate::EventKey, Option<OpenLot>)>,
    pub(super) selections: Vec<LotSelection>,
    pub(super) selected_totals: crate::LotTotals,
    pub(super) totals: crate::LotTotals,
}
