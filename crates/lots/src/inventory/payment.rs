#![doc = r" Payment allocation against inventory."]

use std::collections::BTreeMap;

use clams_ledger::Amount;

use super::Inventory;
use crate::pool::{add_totals, empty_totals, selected_basis};
use crate::{
    Basis, Disposal, DisposalOutcome, EventKey, LotError, LotSelection, OpenLot, PaymentAllocation,
    PaymentEvent, PaymentOutcome,
};

impl Inventory {
    #[doc = r" Atomically debits gross inputs, credits owned outputs and consumes principal"]
    #[doc = r" plus fee from one owner-wide FIFO selection. The two legs share an event key."]
    #[doc = r" # Errors"]
    #[doc = r" Rejects event, gross custody, inventory, arithmetic and combined selection"]
    #[doc = r" record limits. All fallible work precedes mutation; no inventory is cloned."]
    pub fn apply_payment(&mut self, event: PaymentEvent) -> Result<PaymentOutcome, LotError> {
        self.validate_event(event.pool(), event.key())?;
        let positions = self.prepare_custody(event.spend())?;
        let total = event.principal().checked_add(event.spend().fee())?;
        let mut principal = self.payment_leg(&event, event.principal())?;
        let mut fee = if event.spend().fee().value().is_zero() {
            None
        } else {
            Some(self.payment_leg(&event, event.spend().fee())?)
        };
        if self.track_lots {
            let prepared = self.pool.prepare(total)?;
            let (principal_allocation, fee_allocation) = self.allocate_payment(
                &prepared.selections,
                event.principal(),
                total,
                event.allocation(),
            )?;
            principal.selections = principal_allocation.selections;
            principal.totals = principal_allocation.totals;
            if let Some(leg) = fee.as_mut() {
                leg.selections = fee_allocation.selections;
                leg.totals = fee_allocation.totals;
            }
            self.commit_consumption(prepared);
        }
        self.commit_custody(positions);
        self.cursor = Some(event.key().clone());
        Ok(PaymentOutcome {
            event,
            principal,
            fee,
        })
    }

    pub(super) fn allocate_payment(
        &self,
        selections: &[LotSelection],
        principal_quantity_total: Amount,
        total: Amount,
        allocation: PaymentAllocation,
    ) -> Result<(crate::AllocatedOutflow, crate::AllocatedOutflow), LotError> {
        self.allocate_payment_with_receipts(
            selections,
            principal_quantity_total,
            total,
            allocation,
            &BTreeMap::new(),
        )
    }

    pub(super) fn allocate_payment_with_receipts(
        &self,
        selections: &[LotSelection],
        principal_quantity_total: Amount,
        total: Amount,
        allocation: PaymentAllocation,
        receipts: &BTreeMap<EventKey, OpenLot>,
    ) -> Result<(crate::AllocatedOutflow, crate::AllocatedOutflow), LotError> {
        let mut principal = crate::AllocatedOutflow {
            selections: Vec::new(),
            totals: empty_totals(self.scope.zero_basis()),
        };
        let mut fee = principal.clone();
        let mut through = Amount::from_msats(0);
        let mut principal_through = Amount::from_msats(0);
        let mut records = 0_usize;
        for selection in selections {
            through = through.checked_add(selection.quantity)?;
            let next_principal = match allocation {
                PaymentAllocation::PrincipalThenFee => {
                    if through.value() < principal_quantity_total.value() {
                        through
                    } else {
                        principal_quantity_total
                    }
                }
                PaymentAllocation::Proportional => {
                    principal_quantity_total
                        .split_proportional_floor(through, total)?
                        .0
                }
            };
            let principal_quantity = next_principal.checked_sub(principal_through)?;
            principal_through = next_principal;
            let fee_quantity = selection.quantity.checked_sub(principal_quantity)?;
            let principal_basis = match allocation {
                PaymentAllocation::PrincipalThenFee => {
                    let lot = self
                        .pool
                        .get(selection.acquisition.key())
                        .or_else(|| receipts.get(selection.acquisition.key()))
                        .ok_or(LotError::InsufficientInventory)?;
                    selected_basis(lot, principal_quantity)?
                }
                PaymentAllocation::Proportional => {
                    split_basis(&selection.basis, principal_quantity, selection.quantity)?
                }
            };
            let fee_basis = subtract_basis(&selection.basis, &principal_basis)?;
            for (leg, quantity, basis) in [
                (&mut principal, principal_quantity, principal_basis),
                (&mut fee, fee_quantity, fee_basis),
            ] {
                if !quantity.value().is_zero() {
                    records = records.saturating_add(1);
                    if records > self.limits.max_selections() {
                        return Err(LotError::SelectionLimit);
                    }
                    leg.totals = add_totals(&leg.totals, quantity, &basis)?;
                    leg.selections.push(LotSelection {
                        acquisition: selection.acquisition.clone(),
                        quantity,
                        basis,
                    });
                }
            }
        }
        Ok((principal, fee))
    }

    fn payment_leg(
        &self,
        event: &PaymentEvent,
        quantity: Amount,
    ) -> Result<DisposalOutcome, LotError> {
        Ok(DisposalOutcome {
            scope: self.scope.clone(),
            disposal: Disposal::try_new(
                event.key().clone(),
                event.pool().clone(),
                event.evidence().clone(),
                event.spend().custody_id().clone(),
                quantity,
            )?,
            selections: Vec::new(),
            totals: empty_totals(self.scope.zero_basis()),
        })
    }
}

fn split_basis(basis: &Basis, quantity: Amount, total: Amount) -> Result<Basis, LotError> {
    match basis {
        Basis::Known(amount) => Ok(Basis::Known(
            amount.split_proportional_floor(quantity, total)?.0,
        )),
        Basis::Unknown { reference } => Ok(Basis::Unknown {
            reference: reference.clone(),
        }),
    }
}

fn subtract_basis(total: &Basis, part: &Basis) -> Result<Basis, LotError> {
    match (total, part) {
        (Basis::Known(total), Basis::Known(part)) => Ok(Basis::Known(total.checked_sub(*part)?)),
        (Basis::Unknown { reference }, Basis::Unknown { .. }) => Ok(Basis::Unknown {
            reference: reference.clone(),
        }),
        (Basis::Known(_), Basis::Unknown { .. }) | (Basis::Unknown { .. }, Basis::Known(_)) => {
            Err(LotError::BasisKindMismatch)
        }
    }
}
