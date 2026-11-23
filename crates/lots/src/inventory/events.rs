#![doc = r" Acquisition, transfer and disposal applied to inventory."]

use super::Inventory;
use crate::pool::PreparedConsumption;
use crate::{Acquisition, CustodyTransfer, Disposal, DisposalOutcome, LotError, OpenLot};

impl Inventory {
    #[doc = r" Adds an economic lot and its caller-asserted receiving custody position."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects invalid order, duplicate open identifiers, pool/basis mismatch,"]
    #[doc = r" resource limits or exact amount overflow. Failure changes no state."]
    pub fn acquire(&mut self, acquisition: Acquisition) -> Result<(), LotError> {
        self.validate_event(acquisition.pool(), acquisition.key())?;
        self.validate_acquisition(&acquisition)?;
        if self.pool.len() >= self.limits.max_open_lots() {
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
        let key = acquisition.key().clone();
        if self.track_lots {
            let quantity = acquisition.quantity();
            let lot = OpenLot::try_new(acquisition, quantity)?;
            self.pool.add(lot)?;
            self.ids.insert(key.id().clone());
        }
        self.positions.insert(custody_id, balance);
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
        if self.pool.totals().quantity.value() < disposal.quantity().value() {
            return Err(LotError::InsufficientInventory);
        }
        let balance = self.custody_quantity(disposal.custody_id());
        if balance.value() < disposal.quantity().value() {
            return Err(LotError::InsufficientCustodyBalance);
        }
        let balance = balance.checked_sub(disposal.quantity())?;
        let mut prepared = self.pool.prepare(disposal.quantity())?;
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
    pub(super) fn commit_consumption(&mut self, prepared: PreparedConsumption) {
        for key in self.pool.commit(prepared) {
            self.ids.remove(key.id());
        }
    }
}
