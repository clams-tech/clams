#![doc = r" Point-in-time inventory snapshots of a gains ledger, including pooled and grandfathered lots."]

use std::collections::BTreeMap;

use clams_ledger::Amount;

use super::entry::Entry;
use super::{GainsLedger, LedgerError, LedgerSnapshot, SettledDisposal, Settlement};
use crate::pool::{add_totals, empty_totals};
use crate::{Basis, CostMethod, CustodyId, SelectionScope};

impl GainsLedger {
    #[doc = r" Captures the current point-in-time inventory state (open lots, totals, custody balances,"]
    #[doc = r" and remaining portfolio cost when applicable) without mutating the ledger. When events"]
    #[doc = r" are buffered awaiting period or window settlement, settles a provisional copy so"]
    #[doc = r" point-in-time snapshots match [`Self::finish_with_snapshot`]."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns exact arithmetic or lot construction failures."]
    pub fn snapshot(&self) -> Result<LedgerSnapshot, LedgerError> {
        if self.buffer.is_empty() {
            return self.snapshot_settled();
        }
        let mut copy = self.clone();
        let settled = copy.advance(None, Settlement::Provisional)?;
        drop(settled);
        copy.snapshot_settled()
    }

    fn snapshot_settled(&self) -> Result<LedgerSnapshot, LedgerError> {
        let mut lots = Vec::new();
        let mut totals = empty_totals(self.scope.zero_basis());
        for pool in self.grandfathered.values() {
            for lot in pool.lots() {
                totals = add_totals(&totals, lot.remaining_quantity(), &lot.remaining_basis()?)?;
                lots.push(lot.clone());
            }
        }
        for moving in self.grandfathered_transit.values() {
            for lot in moving {
                totals = add_totals(&totals, lot.remaining_quantity(), &lot.remaining_basis()?)?;
                lots.push(lot.clone());
            }
        }
        if self.pooled() {
            let mut held = self.pooled.held.clone();
            if self.policy.method() == CostMethod::PortfolioProportional
                && let Some(position) = held.get_mut(&None)
            {
                position.restate(&self.portfolio)?;
            }
            for position in held
                .into_values()
                .chain(self.pooled.moving.values().cloned())
            {
                for lot in position.into_lots()? {
                    totals =
                        add_totals(&totals, lot.remaining_quantity(), &lot.remaining_basis()?)?;
                    lots.push(lot);
                }
            }
        } else {
            for pool in self.pools.values() {
                for lot in pool.lots() {
                    totals =
                        add_totals(&totals, lot.remaining_quantity(), &lot.remaining_basis()?)?;
                    lots.push(lot.clone());
                }
            }
            for moving in self.transit.values() {
                for lot in moving {
                    totals =
                        add_totals(&totals, lot.remaining_quantity(), &lot.remaining_basis()?)?;
                    lots.push(lot.clone());
                }
            }
        }
        lots.sort_by(|left, right| left.acquisition().key().cmp(right.acquisition().key()));
        let custody = self.custody_snapshot()?;
        let portfolio_cost = (self.policy.method() == CostMethod::PortfolioProportional)
            .then(|| self.portfolio.clone());
        Ok(LedgerSnapshot {
            totals,
            lots,
            custody,
            portfolio_cost,
        })
    }

    #[doc = r" Settles every held disposal as provisional and returns both the settled disposals"]
    #[doc = r" and the final reconciled inventory snapshot."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid designations and lot or amount failures."]
    pub fn finish_with_snapshot(
        mut self,
    ) -> Result<(Vec<SettledDisposal>, LedgerSnapshot), LedgerError> {
        let settled = self.advance(None, Settlement::Provisional)?;
        let snapshot = self.snapshot()?;
        Ok((settled, snapshot))
    }

    fn custody_snapshot(&self) -> Result<BTreeMap<CustodyId, Amount>, LedgerError> {
        if self.policy.scope() == SelectionScope::Pool {
            return Ok(self.custody_balances.clone());
        }
        let mut balances: BTreeMap<CustodyId, Amount> = BTreeMap::new();
        for (location, pool) in self.grandfathered.iter().chain(self.pools.iter()) {
            if let Some(custody) = location {
                add_custody(&mut balances, custody, pool.totals().quantity)?;
            }
        }
        if self.pooled() {
            for (location, position) in &self.pooled.held {
                if let Some(custody) = location {
                    add_custody(&mut balances, custody, position.quantity()?)?;
                }
            }
        }
        Ok(balances)
    }

    #[doc = r" Updates per-custody quantity tracking for snapshots in pool scope."]
    pub(super) fn track_custody(&mut self, entry: &Entry) -> Result<(), LedgerError> {
        match entry {
            Entry::Acquired(acquisition) => add_custody(
                &mut self.custody_balances,
                acquisition.custody_id(),
                acquisition.quantity(),
            ),
            Entry::Disposed(pending) => {
                if !pending.funded.value().is_zero() {
                    sub_custody(
                        &mut self.custody_balances,
                        pending.input.disposal.custody_id(),
                        pending.funded,
                    )?;
                }
                Ok(())
            }
            Entry::Moved { from, to, quantity } => {
                sub_custody(&mut self.custody_balances, from, *quantity)?;
                add_custody(&mut self.custody_balances, to, *quantity)
            }
            Entry::Departed {
                transfer,
                from,
                quantity,
            } => {
                sub_custody(&mut self.custody_balances, from, *quantity)?;
                self.custody_transit.insert(transfer.clone(), *quantity);
                Ok(())
            }
            Entry::Arrived { transfer, to } => {
                if let Some(quantity) = self.custody_transit.remove(transfer) {
                    add_custody(&mut self.custody_balances, to, quantity)?;
                }
                Ok(())
            }
        }
    }
}

fn add_custody(
    balances: &mut BTreeMap<CustodyId, Amount>,
    custody: &CustodyId,
    quantity: Amount,
) -> Result<(), LedgerError> {
    if quantity.value().is_zero() {
        return Ok(());
    }
    let current = balances
        .entry(custody.clone())
        .or_insert_with(|| Amount::from_msats(0));
    *current = current.checked_add(quantity)?;
    Ok(())
}

fn sub_custody(
    balances: &mut BTreeMap<CustodyId, Amount>,
    custody: &CustodyId,
    quantity: Amount,
) -> Result<(), LedgerError> {
    let Some(current) = balances.get_mut(custody) else {
        return Ok(());
    };
    if current.value() <= quantity.value() {
        balances.remove(custody);
    } else {
        *current = current.checked_sub(quantity)?;
    }
    Ok(())
}

#[doc = r" Summarizes a snapshot's total basis as known only when every held unit has known basis."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns a lot error if fallback unknown-basis evidence cannot be constructed."]
pub fn snapshot_basis(snapshot: &LedgerSnapshot) -> Result<Basis, crate::LotError> {
    if snapshot.totals.unknown_basis_quantity.value().is_zero() {
        return Ok(Basis::Known(snapshot.totals.known_basis));
    }
    let reference = match snapshot
        .lots
        .iter()
        .find_map(|lot| match lot.acquisition().basis() {
            Basis::Unknown { reference } => Some(reference.clone()),
            Basis::Known(_) => None,
        }) {
        Some(reference) => reference,
        None => crate::EvidenceRef::try_new("inventory-basis-unknown")?,
    };
    Ok(Basis::Unknown { reference })
}
