#![doc = r" Each custody's and transfer's holdings by time held, tracked under pool scope for a later cutover to custody scope."]

use std::collections::BTreeMap;

use clams_ledger::{Amount, Timestamp};

use crate::ledger::LedgerError;
use crate::ledger::entry::Entry;
use crate::ledger::holdings::Holder;
use crate::{CustodyId, LotError, OpenLot, TransferId};

#[doc = r" Quantities by the time they were first held; spends and moves take the earliest first."]
type Units = BTreeMap<Timestamp, Amount>;

#[doc = r" A custody or transfer to fill at a cutover, with what it holds."]
#[derive(Debug)]
pub(super) struct Target {
    pub(super) holder: Holder,
    pub(super) earliest: Timestamp,
    pub(super) quantity: Amount,
}

#[doc = r" Quantities only, never cost: which custody or transfer holds how much since when. Its"]
#[doc = r" size is bounded by the distinct holding times still held."]
#[derive(Debug, Clone, Default)]
pub(in crate::ledger) struct Holders {
    custodies: BTreeMap<CustodyId, Units>,
    transit: BTreeMap<TransferId, Units>,
}

impl Holders {
    #[doc = r" The holdings of lots held under custody scope, each by its acquisition time."]
    pub(super) fn from_lots<'a>(
        lots: impl Iterator<Item = (&'a Holder, &'a OpenLot)>,
    ) -> Result<Self, LedgerError> {
        let mut holders = Self::default();
        for (holder, lot) in lots {
            let at = lot.acquisition().key().at();
            let quantity = lot.remaining_quantity();
            match holder {
                Holder::Location(location) => {
                    let custody = location.clone().ok_or(LedgerError::CutoverInventory)?;
                    add(holders.custodies.entry(custody).or_default(), at, quantity)?;
                }
                Holder::Transit(transfer) => {
                    add(
                        holders.transit.entry(transfer.clone()).or_default(),
                        at,
                        quantity,
                    )?;
                }
            }
        }
        Ok(holders)
    }

    #[doc = r" Applies one event in causal order."]
    pub(in crate::ledger) fn record(&mut self, entry: &Entry) -> Result<(), LedgerError> {
        match entry {
            Entry::Acquired(acquisition) => add(
                self.custodies
                    .entry(acquisition.custody_id().clone())
                    .or_default(),
                acquisition.key().at(),
                acquisition.quantity(),
            ),
            Entry::Disposed(pending) => {
                if pending.funded.value().is_zero() {
                    Ok(())
                } else {
                    let disposal = &pending.input.disposal;
                    self.take(disposal.custody_id(), pending.funded).map(drop)
                }
            }
            Entry::Moved { from, to, quantity } => {
                let moved = self.take(from, *quantity)?;
                merge(self.custodies.entry(to.clone()).or_default(), moved)
            }
            Entry::Departed {
                transfer,
                from,
                quantity,
            } => {
                let moved = self.take(from, *quantity)?;
                self.transit.insert(transfer.clone(), moved);
                Ok(())
            }
            Entry::Arrived { transfer, to } => {
                let moved = self
                    .transit
                    .remove(transfer)
                    .ok_or(LedgerError::MissingTransfer)?;
                merge(self.custodies.entry(to.clone()).or_default(), moved)
            }
        }
    }

    fn take(&mut self, custody: &CustodyId, quantity: Amount) -> Result<Units, LedgerError> {
        let units = self
            .custodies
            .get_mut(custody)
            .ok_or(LotError::InsufficientInventory)?;
        let mut taken = Units::new();
        let mut wanted = quantity;
        while !wanted.value().is_zero() {
            let Some(mut first) = units.first_entry() else {
                return Err(LotError::InsufficientInventory.into());
            };
            let at = *first.key();
            let held = *first.get();
            let share = if held.value() <= wanted.value() {
                first.remove();
                held
            } else {
                *first.get_mut() = held.checked_sub(wanted)?;
                wanted
            };
            add(&mut taken, at, share)?;
            wanted = wanted.checked_sub(share)?;
        }
        if units.is_empty() {
            self.custodies.remove(custody);
        }
        Ok(taken)
    }

    #[doc = r" Every custody and transfer holding anything, the one held longest first, ties in holder"]
    #[doc = r" order."]
    pub(super) fn targets(&self) -> Result<Vec<Target>, LedgerError> {
        let custodies = self
            .custodies
            .iter()
            .map(|(custody, units)| (Holder::Location(Some(custody.clone())), units));
        let transit = self
            .transit
            .iter()
            .map(|(transfer, units)| (Holder::Transit(transfer.clone()), units));
        let mut targets = Vec::new();
        for (holder, units) in custodies.chain(transit) {
            let Some(earliest) = units.keys().next().copied() else {
                continue;
            };
            let mut quantity = Amount::from_msats(0);
            for held in units.values() {
                quantity = quantity.checked_add(*held)?;
            }
            targets.push(Target {
                holder,
                earliest,
                quantity,
            });
        }
        targets.sort_by(|left, right| {
            (left.earliest, &left.holder).cmp(&(right.earliest, &right.holder))
        });
        Ok(targets)
    }
}

fn add(units: &mut Units, at: Timestamp, quantity: Amount) -> Result<(), LedgerError> {
    let held = units.entry(at).or_insert(Amount::from_msats(0));
    *held = held.checked_add(quantity)?;
    Ok(())
}

fn merge(units: &mut Units, moved: Units) -> Result<(), LedgerError> {
    for (at, quantity) in moved {
        add(units, at, quantity)?;
    }
    Ok(())
}
