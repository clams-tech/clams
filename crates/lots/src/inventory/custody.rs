#![doc = r" Custody credits and spends applied to inventory."]

use super::Inventory;
use crate::CustodyId;
use crate::{CustodyEvent, CustodyOutcome, CustodySpend, Disposal, LotError};
use clams_ledger::Amount;

impl Inventory {
    #[doc = r" Atomically applies gross custody inputs, owned output credits and FIFO fee."]
    #[doc = r" Principal retains its original economic lots and basis."]
    #[doc = r" # Errors"]
    #[doc = r" Rejects ordering, identity, custody, amount or resource-limit failures"]
    #[doc = r" without changing any custody, lot, pending transfer or cursor."]
    pub fn apply_custody(&mut self, event: CustodyEvent) -> Result<CustodyOutcome, LotError> {
        self.validate_event(event.pool(), event.key())?;
        let positions = self.prepare_custody(event.spend())?;
        let fee = event.spend().fee();
        let fee = if fee.value().is_zero() {
            None
        } else {
            let disposal = Disposal::try_new(
                event.key().clone(),
                event.pool().clone(),
                event.evidence().clone(),
                event.spend().custody_id().clone(),
                fee,
            )?;
            if self.track_lots {
                let prepared = self.pool.prepare(fee)?;
                self.commit_fee(Some((disposal, Some(prepared))))
            } else {
                self.commit_fee(Some((disposal, None)))
            }
        };
        self.commit_custody(positions);
        self.cursor = Some(event.key().clone());
        Ok(CustodyOutcome { event, fee })
    }

    pub(super) fn prepare_custody(
        &self,
        spend: &CustodySpend,
    ) -> Result<Vec<(CustodyId, Amount)>, LotError> {
        let before = self.custody_quantity(spend.custody_id());
        if before.value() < spend.gross_input().value() {
            return Err(LotError::InsufficientCustodyBalance);
        }
        let mut source = before.checked_sub(spend.gross_input())?;
        let mut changes = Vec::with_capacity(spend.credits().len().saturating_add(1));
        let mut count = self.positions.len();
        for credit in spend.credits() {
            if credit.custody_id() == spend.custody_id() {
                source = source.checked_add(credit.quantity())?;
            } else {
                let balance = self
                    .custody_quantity(credit.custody_id())
                    .checked_add(credit.quantity())?;
                if !self.positions.contains_key(credit.custody_id()) {
                    count = count.saturating_add(1);
                }
                changes.push((credit.custody_id().clone(), balance));
            }
        }
        if source.value().is_zero() {
            count = count.saturating_sub(1);
        }
        if count > self.limits.max_custody_positions() {
            return Err(LotError::CustodyLimit);
        }
        changes.push((spend.custody_id().clone(), source));
        Ok(changes)
    }

    pub(super) fn commit_custody(&mut self, positions: Vec<(CustodyId, Amount)>) {
        for (custody_id, quantity) in positions {
            self.set_custody(custody_id, quantity);
        }
    }
}
