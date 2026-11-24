#![doc = r" Open economic lots of one pool, their running totals and one policy's consumption order."]

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound;

use clams_ledger::Amount;

use crate::{Basis, EventKey, LotError, LotSelection, LotTotals, OpenLot, SelectionPolicy};

mod order;

pub(crate) use order::{DisposalPrice, Take};

#[doc = r" Open lots keyed by acquisition, indexed for the policy, with exact running totals."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Pool {
    policy: SelectionPolicy,
    max_selections: usize,
    lots: BTreeMap<EventKey, OpenLot>,
    ranked: BTreeSet<order::CostRank>,
    totals: LotTotals,
}

#[doc = r" A planned consumption: the lot changes, selections and totals it commits."]
pub(crate) struct PreparedConsumption {
    pub(crate) changes: Vec<(EventKey, Option<OpenLot>)>,
    pub(crate) selections: Vec<LotSelection>,
    pub(crate) selected_totals: LotTotals,
    pub(crate) totals: LotTotals,
}

impl Pool {
    pub(crate) fn new(policy: SelectionPolicy, zero_basis: Amount, max_selections: usize) -> Self {
        Self {
            policy,
            max_selections,
            lots: BTreeMap::new(),
            ranked: BTreeSet::new(),
            totals: empty_totals(zero_basis),
        }
    }

    pub(crate) const fn policy(&self) -> SelectionPolicy {
        self.policy
    }

    pub(crate) const fn totals(&self) -> &LotTotals {
        &self.totals
    }

    pub(crate) fn len(&self) -> usize {
        self.lots.len()
    }

    pub(crate) fn lots(&self) -> impl ExactSizeIterator<Item = &OpenLot> {
        self.lots.values()
    }

    #[doc = r" Open lots from `from` on in key order, or every lot when `from` is absent."]
    pub(crate) fn lots_from(&self, from: Option<&EventKey>) -> impl Iterator<Item = &OpenLot> {
        self.lots
            .range((
                from.map_or(Bound::Unbounded, Bound::Included),
                Bound::Unbounded,
            ))
            .map(|(_, lot)| lot)
    }

    pub(crate) fn get(&self, key: &EventKey) -> Option<&OpenLot> {
        self.lots.get(key)
    }

    #[doc = r" Adds a lot's remaining quantity and basis to the totals, then indexes it."]
    pub(crate) fn add(&mut self, lot: OpenLot) -> Result<(), LotError> {
        self.totals = add_totals(
            &self.totals,
            lot.remaining_quantity(),
            &lot.remaining_basis()?,
        )?;
        self.insert_lot(lot);
        Ok(())
    }

    #[doc = r" Plans taking `quantity` in policy order without changing the pool."]
    pub(crate) fn prepare(&self, quantity: Amount) -> Result<PreparedConsumption, LotError> {
        if self.totals.quantity.value() < quantity.value() {
            return Err(LotError::InsufficientInventory);
        }
        let takes = self.select_takes(quantity)?;
        self.prepare_takes(takes)
    }

    #[doc = r" Plans the given takes, each at most its lot's remaining quantity."]
    pub(crate) fn prepare_takes(
        &self,
        takes: Vec<Take<'_>>,
    ) -> Result<PreparedConsumption, LotError> {
        let mut selections = Vec::with_capacity(takes.len());
        let mut changes = Vec::with_capacity(takes.len());
        let mut selected_totals = empty_totals(Amount::zero(self.totals.known_basis.precision())?);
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
        let totals = LotTotals {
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

    #[doc = r" Takes `quantity` in policy order and returns the selections."]
    pub(crate) fn take(&mut self, quantity: Amount) -> Result<Vec<LotSelection>, LotError> {
        let mut prepared = self.prepare(quantity)?;
        let selections = std::mem::take(&mut prepared.selections);
        self.commit(prepared);
        Ok(selections)
    }

    #[doc = r" Takes `quantity` from the lot with `key`, failing when it holds less."]
    pub(crate) fn take_from(
        &mut self,
        key: &EventKey,
        quantity: Amount,
    ) -> Result<LotSelection, LotError> {
        let (key, lot) = self
            .lots
            .get_key_value(key)
            .ok_or(LotError::InsufficientInventory)?;
        if lot.remaining_quantity().value() < quantity.value() {
            return Err(LotError::InsufficientInventory);
        }
        let mut prepared = self.prepare_takes(vec![(key, lot, quantity)])?;
        let selection = prepared
            .selections
            .pop()
            .ok_or(LotError::InsufficientInventory)?;
        self.commit(prepared);
        Ok(selection)
    }

    #[doc = r" Adds a lot, merging it with an open part of the same acquisition into one lot whose"]
    #[doc = r" quantity and basis are the parts' remaining sums."]
    pub(crate) fn receive(&mut self, lot: OpenLot) -> Result<(), LotError> {
        let Some(existing) = self.lots.get(lot.acquisition().key()) else {
            return self.add(lot);
        };
        let quantity = existing
            .remaining_quantity()
            .checked_add(lot.remaining_quantity())?;
        let basis = match (existing.remaining_basis()?, lot.remaining_basis()?) {
            (Basis::Known(left), Basis::Known(right)) => Basis::Known(left.checked_add(right)?),
            (Basis::Unknown { reference }, Basis::Unknown { .. }) => Basis::Unknown { reference },
            (Basis::Known(_), Basis::Unknown { .. }) | (Basis::Unknown { .. }, Basis::Known(_)) => {
                return Err(LotError::BasisKindMismatch);
            }
        };
        let merged = OpenLot::try_new(
            lot.acquisition().with_quantity_and_basis(quantity, basis)?,
            quantity,
        )?;
        self.remove_open(lot.acquisition().key())?;
        self.add(merged)
    }

    #[doc = r" Removes an open lot and its share of the totals."]
    pub(crate) fn remove_open(&mut self, key: &EventKey) -> Result<OpenLot, LotError> {
        let lot = self
            .lots
            .get(key)
            .cloned()
            .ok_or(LotError::InsufficientInventory)?;
        let prepared = self.prepare_takes(vec![(key, &lot, lot.remaining_quantity())])?;
        self.commit(prepared);
        Ok(lot)
    }

    #[doc = r" Applies a planned consumption and returns the keys of the lots it emptied."]
    pub(crate) fn commit(&mut self, prepared: PreparedConsumption) -> Vec<EventKey> {
        let mut emptied = Vec::new();
        for (key, updated) in prepared.changes {
            if let Some(lot) = updated {
                self.insert_lot(lot);
            } else {
                self.remove_lot(&key);
                emptied.push(key);
            }
        }
        self.totals = prepared.totals;
        emptied
    }
}

pub(crate) fn empty_totals(zero_basis: Amount) -> LotTotals {
    LotTotals {
        quantity: Amount::from_msats(0),
        known_basis: zero_basis,
        unknown_basis_quantity: Amount::from_msats(0),
    }
}

pub(crate) fn add_totals(
    totals: &LotTotals,
    quantity: Amount,
    basis: &Basis,
) -> Result<LotTotals, LotError> {
    let mut next = totals.clone();
    next.quantity = next.quantity.checked_add(quantity)?;
    match basis {
        Basis::Known(amount) => next.known_basis = next.known_basis.checked_add(*amount)?,
        Basis::Unknown { .. } => {
            next.unknown_basis_quantity = next.unknown_basis_quantity.checked_add(quantity)?;
        }
    }
    Ok(next)
}

#[doc = r" The basis of the next `quantity` of a lot under its cumulative floor allocation."]
pub(crate) fn selected_basis(lot: &OpenLot, quantity: Amount) -> Result<Basis, LotError> {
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
