#![doc = r" Restoring inventory from opening lots and positions."]

use super::{Inventory, add_totals};
use crate::{
    CustodyBalance, EventKey, InventoryLimits, InventoryOrigin, LotError, OpenLot,
    OpeningInventory, PendingTransfer, PoolScope, SelectionPolicy,
};
use clams_ledger::Amount;

impl Inventory {
    #[doc = r" Restores caller-asserted complete open lots, custody positions and pending transit."]
    #[doc = r" Pending departures must be at or before the cursor, with arrivals after it."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects exceeded lot/custody/pending bounds, duplicate identities, future lots,"]
    #[doc = r" invalid pending chronology, mismatched pool or units, nonpositive positions,"]
    #[doc = r" unequal custody-plus-transit and economic quantities, and overflow."]
    pub fn from_opening(
        scope: PoolScope,
        policy: SelectionPolicy,
        opening: OpeningInventory,
        limits: InventoryLimits,
    ) -> Result<Self, LotError> {
        validate_opening_bounds(&opening, &scope, policy, &limits)?;
        let mut inventory = Self::new(scope, policy, opening.reference.clone(), limits);
        inventory.restore_opening_lots(opening.lots, &opening.through)?;
        let mut position_total = inventory.restore_opening_positions(opening.positions)?;
        for pending in opening.pending {
            position_total =
                inventory.restore_opening_transfer(pending, &opening.through, position_total)?;
        }
        if position_total != inventory.totals.quantity {
            return Err(LotError::OpeningQuantityMismatch);
        }
        inventory.cursor = Some(opening.through.clone());
        inventory.origin = InventoryOrigin::Opening {
            reference: opening.reference,
            through: opening.through,
        };
        Ok(inventory)
    }

    fn restore_opening_lots(
        &mut self,
        lots: Vec<OpenLot>,
        through: &EventKey,
    ) -> Result<(), LotError> {
        for lot in lots {
            let acquisition = lot.acquisition();
            self.validate_acquisition(acquisition)?;
            if acquisition.key() > through {
                return Err(LotError::FutureOpeningLot);
            }
            if !self.ids.insert(acquisition.key().id().clone()) {
                return Err(LotError::DuplicateLot);
            }
            self.totals = add_totals(
                &self.totals,
                lot.remaining_quantity(),
                &lot.remaining_basis()?,
            )?;
            self.insert_lot(lot);
        }
        Ok(())
    }

    fn restore_opening_positions(
        &mut self,
        positions: Vec<CustodyBalance>,
    ) -> Result<Amount, LotError> {
        let mut position_total = Amount::from_msats(0);
        for balance in positions {
            if balance.quantity.precision() != 3 || balance.quantity.value().is_zero() {
                return Err(LotError::InvalidQuantity);
            }
            if self
                .positions
                .insert(balance.custody_id, balance.quantity)
                .is_some()
            {
                return Err(LotError::DuplicateCustody);
            }
            position_total = position_total.checked_add(balance.quantity)?;
        }
        Ok(position_total)
    }

    fn restore_opening_transfer(
        &mut self,
        pending: PendingTransfer,
        through: &EventKey,
        position_total: Amount,
    ) -> Result<Amount, LotError> {
        let plan = pending.plan();
        if plan.pool() != self.scope.id() {
            return Err(LotError::PoolMismatch);
        }
        if plan.departure().key() > through || plan.arrival().key() <= through {
            return Err(LotError::InvalidOpeningTransfer);
        }
        for key in [plan.departure().key(), plan.arrival().key()] {
            if self.ids.contains(key.id()) {
                return Err(LotError::DuplicateLot);
            }
            if !self.active_event_ids.insert(key.id().clone()) {
                return Err(LotError::DuplicateTransfer);
            }
        }
        let position_total = position_total.checked_add(plan.principal())?;
        self.arrivals.insert(plan.arrival().key().clone());
        if self.pending.insert(plan.id().clone(), pending).is_some() {
            return Err(LotError::DuplicateTransfer);
        }
        Ok(position_total)
    }
}

fn validate_opening_bounds(
    opening: &OpeningInventory,
    scope: &PoolScope,
    policy: SelectionPolicy,
    limits: &InventoryLimits,
) -> Result<(), LotError> {
    if &opening.scope != scope || opening.policy != policy {
        return Err(LotError::OpeningContextMismatch);
    }
    if opening.lots.len() > limits.max_open_lots() {
        return Err(LotError::OpenLotLimit);
    }
    if opening.positions.len() > limits.max_custody_positions() {
        return Err(LotError::CustodyLimit);
    }
    if opening.pending.len() > limits.max_pending_transfers() {
        return Err(LotError::PendingTransferLimit);
    }
    Ok(())
}
