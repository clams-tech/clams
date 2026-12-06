#![doc = r" Lots held by location and in transit, and settling one event against them."]

mod grandfathered;

use std::collections::VecDeque;

use clams_ledger::Amount;

use super::entry::{Entry, Pending, Selected};
use super::{DisposalTreatment, GainsLedger, LedgerError, MatchedBy, SettledDisposal, Settlement};
use crate::pool::Pool;
use crate::realized_gains::DisposalLeg;
use crate::{
    Basis, CostMethod, CustodyId, FeePolicy, LotSelection, OpenLot, SelectionPolicy, TransferId,
};

#[doc = r" What holds an open lot: a custody location, or a transfer between owned custodies."]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Holder {
    Location(Option<CustodyId>),
    Transit(TransferId),
}

impl GainsLedger {
    pub(super) fn new_pool(&self, policy: crate::SelectionPolicy) -> Pool {
        Pool::new(policy, self.scope.zero_basis(), Some(self.max_selections))
    }

    pub(super) fn pool_mut(&mut self, location: Option<CustodyId>) -> &mut Pool {
        let pool = self.new_pool(self.policy.order());
        self.pools.entry(location).or_insert(pool)
    }

    pub(super) fn grandfathered_mut(&mut self, location: Option<CustodyId>) -> &mut Pool {
        let pool = self.new_pool(SelectionPolicy::Fifo);
        self.grandfathered.entry(location).or_insert(pool)
    }

    #[doc = r" Total quantity in every location and in transit."]
    pub(super) fn holdings(&self) -> Result<Amount, LedgerError> {
        let mut total = self.pooled_holdings()?;
        for pool in self.pools.values().chain(self.grandfathered.values()) {
            total = total.checked_add(pool.totals().quantity)?;
        }
        for lots in self
            .transit
            .values()
            .chain(self.grandfathered_transit.values())
        {
            for lot in lots {
                total = total.checked_add(lot.remaining_quantity())?;
            }
        }
        Ok(total)
    }

    #[doc = r" Settles one event now; `rest` holds the later events of its bucket."]
    pub(super) fn process(
        &mut self,
        entry: Entry,
        rest: &mut VecDeque<Entry>,
        settlement: Settlement,
    ) -> Result<Option<SettledDisposal>, LedgerError> {
        if self.pooled() {
            return self.process_pooled(entry, rest, settlement);
        }
        match entry {
            Entry::Acquired(acquisition) => {
                self.add_to_portfolio(acquisition.basis())?;
                let location = self.location(acquisition.custody_id());
                let quantity = acquisition.quantity();
                self.pool_mut(location)
                    .receive(OpenLot::try_new(acquisition, quantity)?)?;
                Ok(None)
            }
            Entry::Disposed(pending) => self.process_disposal(*pending, rest, settlement),
            Entry::Moved { from, to, quantity } => {
                let (gf_lots, active_lots) = self.take_custody_move(&from, quantity)?;
                self.receive_grandfathered(&to, gf_lots)?;
                self.receive_lots(&to, active_lots)?;
                Ok(None)
            }
            Entry::Departed {
                transfer,
                from,
                quantity,
            } => {
                let (gf_lots, active_lots) = self.take_custody_move(&from, quantity)?;
                if !gf_lots.is_empty() {
                    self.grandfathered_transit.insert(transfer.clone(), gf_lots);
                }
                self.transit.insert(transfer, active_lots);
                Ok(None)
            }
            Entry::Arrived { transfer, to } => {
                let gf_lots = self
                    .grandfathered_transit
                    .remove(&transfer)
                    .unwrap_or_default();
                let lots = self
                    .transit
                    .remove(&transfer)
                    .ok_or(LedgerError::MissingTransfer)?;
                self.receive_grandfathered(&to, gf_lots)?;
                self.receive_lots(&to, lots)?;
                Ok(None)
            }
        }
    }

    pub(super) fn process_disposal(
        &mut self,
        mut pending: Pending,
        rest: &mut VecDeque<Entry>,
        settlement: Settlement,
    ) -> Result<Option<SettledDisposal>, LedgerError> {
        if pending.unmatched.value().is_zero() {
            let settled = self.settle(pending, settlement)?;
            return Ok(Some(settled));
        }
        if self.policy.fee_policy() == FeePolicy::NonCession
            && pending.input.leg == DisposalLeg::Fee
        {
            if self.policy.method() == CostMethod::PortfolioProportional
                && self.grandfathered_quantity(None).value().is_zero()
            {
                return self.portfolio_disposal(pending, settlement).map(Some);
            }
            return self.non_cession_fee(pending, settlement).map(Some);
        }
        self.take_grandfathered(&mut pending)?;
        if pending.unmatched.value().is_zero() {
            let settled = self.settle(pending, settlement)?;
            return Ok(Some(settled));
        }
        if self.policy.method() == CostMethod::PortfolioProportional {
            return self.portfolio_disposal(pending, settlement).map(Some);
        }
        self.take_by_method(&mut pending)?;
        let mut settled = self.settle(pending, settlement)?;
        if settled.treatment == DisposalTreatment::Taxable {
            if self.pooled() {
                self.defer_pooled(&mut settled, rest)?;
            } else {
                self.defer(&mut settled, rest)?;
            }
        }
        Ok(Some(settled))
    }

    fn take_custody_move(
        &mut self,
        from: &CustodyId,
        quantity: Amount,
    ) -> Result<(Vec<OpenLot>, Vec<OpenLot>), LedgerError> {
        let (gf_lots, rest) = self.take_grandfathered_move(from, quantity)?;
        let active_lots = if rest.value().is_zero() {
            Vec::new()
        } else {
            self.take_lots(from, rest)?
        };
        Ok((gf_lots, active_lots))
    }

    #[doc = r" Takes the disposal's unmatched quantity by designation or in the policy's order. Each"]
    #[doc = r" row carries its acquisition's identity, also when it comes from a loss-deferral piece;"]
    #[doc = r" consecutive pieces of one acquisition with one holding start and basis kind are one row."]
    pub(super) fn take_by_method(&mut self, pending: &mut Pending) -> Result<(), LedgerError> {
        if self.pooled() {
            return self.take_pooled(pending);
        }
        if pending.unmatched.value().is_zero() {
            return Ok(());
        }
        let location = self.location(pending.input.disposal.custody_id());
        let designated = matches!(
            self.policy.method(),
            CostMethod::SpecificIdentification { .. }
        )
        .then(|| {
            self.designations
                .get(&(pending.input.disposal.key().id().clone(), pending.input.leg))
                .cloned()
        })
        .flatten();
        let (selections, matched_by) = match designated {
            Some(lots) => (
                self.take_designated(pending, location, &lots)?,
                MatchedBy::Designation,
            ),
            None => (self.take_in_order(pending, location)?, MatchedBy::Method),
        };
        pending.unmatched = Amount::from_msats(0);
        let mut after_piece = false;
        for (mut selection, loss_basis) in selections {
            let adjustment = self
                .deferred
                .allocate(selection.acquisition.key().id(), selection.quantity)?;
            let id = selection.acquisition.key().id().clone();
            let acquisition = self.deferred.identity(&id).clone();
            let piece = acquisition != id;
            if !self.is_open(selection.acquisition.key()) {
                self.deferred.release(&id);
            }
            selection.acquisition = selection.acquisition.with_id(acquisition);
            let selected = Selected {
                selection: selection.into(),
                matched_by,
                adjustment,
                loss_basis,
                grandfathered: false,
                portfolio: None,
            };
            let previous = pending.selected.last_mut().filter(|_| after_piece && piece);
            match previous {
                Some(previous) if previous.absorbs(&selected) => previous.absorb(&selected)?,
                _ => pending.selected.push(selected),
            }
            after_piece = piece;
        }
        Ok(())
    }

    #[doc = r" Whether any units of the acquisition with `key` are still held or in transit."]
    fn is_open(&self, key: &crate::EventKey) -> bool {
        self.pools.values().any(|pool| pool.get(key).is_some())
            || self
                .transit
                .values()
                .flatten()
                .any(|lot| lot.acquisition().key() == key)
    }

    #[doc = r" Takes lots from a custody in policy order, as parts that keep their own basis."]
    fn take_lots(
        &mut self,
        from: &CustodyId,
        quantity: Amount,
    ) -> Result<Vec<OpenLot>, LedgerError> {
        let Some(location) = self.location(from) else {
            return Ok(Vec::new());
        };
        self.pool_mut(Some(location))
            .take_with_loss_basis(quantity)?
            .into_iter()
            .map(|(selection, loss_basis)| part(selection, loss_basis))
            .collect()
    }

    fn receive_lots(&mut self, to: &CustodyId, lots: Vec<OpenLot>) -> Result<(), LedgerError> {
        let Some(location) = self.location(to) else {
            return Ok(());
        };
        let pool = self.pool_mut(Some(location));
        for lot in lots {
            pool.receive(lot)?;
        }
        Ok(())
    }

    pub(super) fn add_to_portfolio(&mut self, basis: &Basis) -> Result<(), LedgerError> {
        if self.policy.method() != CostMethod::PortfolioProportional {
            return Ok(());
        }
        self.portfolio = match (&self.portfolio, basis) {
            (Basis::Known(total), Basis::Known(cost)) => Basis::Known(total.checked_add(*cost)?),
            (Basis::Unknown { reference }, _) | (Basis::Known(_), Basis::Unknown { reference }) => {
                Basis::Unknown {
                    reference: reference.clone(),
                }
            }
        };
        Ok(())
    }
}

#[doc = r" A selected quantity restated as an open lot with exactly its selected basis."]
pub(super) fn part(
    selection: LotSelection,
    loss_basis: Option<Amount>,
) -> Result<OpenLot, LedgerError> {
    let acquisition = selection.acquisition.with_quantity_basis_and_loss_basis(
        selection.quantity,
        selection.basis,
        loss_basis,
    )?;
    Ok(OpenLot::try_new(acquisition, selection.quantity)?)
}
