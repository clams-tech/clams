#![doc = r" Ledger dispatch and custody operations against pooled average-cost positions."]

use std::collections::VecDeque;

use clams_ledger::Amount;

use super::Position;
use crate::ledger::entry::{Entry, Pending, Selected};
use crate::ledger::{GainsLedger, LedgerError, MatchedBy, SettledDisposal, Settlement};
use crate::{Acquisition, CostMethod, CustodyId, SelectionPolicy};

impl GainsLedger {
    #[doc = r" Whether the method costs disposals against pooled positions instead of lots."]
    pub(in crate::ledger) const fn pooled(&self) -> bool {
        matches!(
            self.policy.method(),
            CostMethod::Select(SelectionPolicy::AverageCost)
                | CostMethod::PeriodicAverage(_)
                | CostMethod::PortfolioProportional
        )
    }

    pub(in crate::ledger) fn position_mut(&mut self, location: Option<CustodyId>) -> &mut Position {
        let zero = self.scope.zero_basis();
        self.pooled
            .held
            .entry(location)
            .or_insert_with(|| Position::new(zero))
    }

    #[doc = r" Total quantity of every pooled position, held or in transit."]
    pub(in crate::ledger) fn pooled_holdings(&self) -> Result<Amount, LedgerError> {
        let mut total = Amount::from_msats(0);
        for position in self.pooled.held.values().chain(self.pooled.moving.values()) {
            total = total.checked_add(position.quantity()?)?;
        }
        Ok(total)
    }

    #[doc = r" Settles one event against pooled positions; `rest` holds the later events of its bucket."]
    pub(in crate::ledger) fn process_pooled(
        &mut self,
        entry: Entry,
        rest: &mut VecDeque<Entry>,
        settlement: Settlement,
    ) -> Result<Option<SettledDisposal>, LedgerError> {
        match entry {
            Entry::Acquired(acquisition) => {
                self.add_to_portfolio(acquisition.basis())?;
                self.receive_pooled(&acquisition)?;
            }
            Entry::Disposed(pending) => return self.process_disposal(*pending, rest, settlement),
            Entry::Moved { from, to, quantity } => {
                let (gf_lots, rest) = self.take_grandfathered_move(&from, quantity)?;
                self.receive_grandfathered(&to, gf_lots)?;
                if !rest.value().is_zero()
                    && let Some(moved) = self.take_position(&from, rest)?
                {
                    self.position_mut(self.location(&to)).merge(moved)?;
                }
            }
            Entry::Departed {
                transfer,
                from,
                quantity,
            } => {
                let (gf_lots, rest) = self.take_grandfathered_move(&from, quantity)?;
                if !gf_lots.is_empty() {
                    self.grandfathered_transit.insert(transfer.clone(), gf_lots);
                }
                let moved = if rest.value().is_zero() {
                    Position::new(self.scope.zero_basis())
                } else {
                    self.take_position(&from, rest)?
                        .unwrap_or_else(|| Position::new(self.scope.zero_basis()))
                };
                self.pooled.moving.insert(transfer, moved);
            }
            Entry::Arrived { transfer, to } => {
                let gf_lots = self
                    .grandfathered_transit
                    .remove(&transfer)
                    .unwrap_or_default();
                let moved = self
                    .pooled
                    .moving
                    .remove(&transfer)
                    .ok_or(LedgerError::MissingTransfer)?;
                self.receive_grandfathered(&to, gf_lots)?;
                if let Some(location) = self.location(&to) {
                    self.position_mut(Some(location)).merge(moved)?;
                }
            }
        }
        Ok(None)
    }

    fn receive_pooled(&mut self, acquisition: &Acquisition) -> Result<(), LedgerError> {
        let location = self.location(acquisition.custody_id());
        self.position_mut(location).receive(acquisition)?;
        let Some(deferral) = self.policy.deferral() else {
            return Ok(());
        };
        let day = self.policy.day(acquisition.key().at());
        let first = day.saturating_sub(i64::from(deferral.days_before()));
        while self
            .pooled
            .recent
            .front()
            .is_some_and(|(earlier, _, _)| *earlier < first)
        {
            self.pooled.recent.pop_front();
        }
        self.pooled
            .recent
            .push_back((day, acquisition.evidence().clone(), acquisition.quantity()));
        Ok(())
    }

    #[doc = r" Takes units of a custody's position pro rata; nothing moves under pool scope."]
    fn take_position(
        &mut self,
        from: &CustodyId,
        quantity: Amount,
    ) -> Result<Option<Position>, LedgerError> {
        let Some(location) = self.location(from) else {
            return Ok(None);
        };
        self.position_mut(Some(location)).take(quantity).map(Some)
    }

    #[doc = r" Takes the disposal's unmatched quantity from its location's pooled position."]
    pub(in crate::ledger) fn take_pooled(
        &mut self,
        pending: &mut Pending,
    ) -> Result<(), LedgerError> {
        if pending.unmatched.value().is_zero() {
            return Ok(());
        }
        let location = self.location(pending.input.disposal.custody_id());
        let taken = self.position_mut(location).take(pending.unmatched)?;
        pending.unmatched = Amount::from_msats(0);
        pending
            .selected
            .extend(taken.into_rows().into_iter().map(|selection| Selected {
                selection,
                matched_by: MatchedBy::Pool,
                adjustment: None,
                loss_basis: None,
                grandfathered: false,
                portfolio: None,
            }));
        Ok(())
    }
}
