#![doc = r" Grandfathered segregated lot pools and non-cession Bitcoin fee disposal handling."]

use clams_ledger::Amount;

use super::part;
use crate::ledger::entry::{Pending, Selected};
use crate::ledger::{GainsLedger, LedgerError, MatchedBy, SettledDisposal, Settlement};
use crate::realized_gains::{Proceeds, RowSelection, RowSource};
use crate::{Basis, CostMethod, CustodyId, EvidenceRef, OpenLot, SelectionPolicy};

impl GainsLedger {
    pub(in crate::ledger) fn non_cession_fee(
        &mut self,
        mut pending: Pending,
        settlement: Settlement,
    ) -> Result<SettledDisposal, LedgerError> {
        let total_quantity = pending.input.disposal.quantity();
        self.take_grandfathered(&mut pending)?;
        if !pending.unmatched.value().is_zero() {
            let location = self.location(pending.input.disposal.custody_id());
            if self.pooled() {
                if self.policy.method() == CostMethod::Select(SelectionPolicy::AverageCost) {
                    self.position_mut(location)
                        .take_without_cost(pending.unmatched)?;
                } else {
                    self.position_mut(location).take(pending.unmatched)?;
                }
                if self.policy.method() == CostMethod::PortfolioProportional
                    && self.holdings()?.value().is_zero()
                    && matches!(self.portfolio, Basis::Known(_))
                {
                    self.portfolio = Basis::Known(self.scope.zero_basis());
                }
            } else {
                let _taken = self.pool_mut(location).take(pending.unmatched)?;
            }
            pending.unmatched = Amount::from_msats(0);
        }
        let proceeds = &pending.input.proceeds;
        pending.input.proceeds = Proceeds::try_new(
            proceeds.asset(),
            proceeds.precision(),
            Basis::Known(Amount::zero(proceeds.precision())?),
            EvidenceRef::try_new("fee-not-a-cession")?,
        )?;
        pending.selected = vec![Selected {
            selection: RowSelection {
                source: RowSource::Pool,
                quantity: total_quantity,
                basis: Basis::Known(self.scope.zero_basis()),
            },
            matched_by: MatchedBy::Pool,
            adjustment: None,
            loss_basis: None,
            grandfathered: false,
            portfolio: None,
        }];
        self.settle(pending, settlement)
    }

    pub(in crate::ledger) fn grandfathered_quantity(&self, location: Option<&CustodyId>) -> Amount {
        let key = location.cloned();
        self.grandfathered
            .get(&key)
            .map_or_else(|| Amount::from_msats(0), |pool| pool.totals().quantity)
    }

    pub(in crate::ledger) fn take_grandfathered(
        &mut self,
        pending: &mut Pending,
    ) -> Result<(), LedgerError> {
        if pending.unmatched.value().is_zero() {
            return Ok(());
        }
        let location = self.location(pending.input.disposal.custody_id());
        let available = self.grandfathered_quantity(location.as_ref());
        if available.value().is_zero() {
            return Ok(());
        }
        let take = if available.value() < pending.unmatched.value() {
            available
        } else {
            pending.unmatched
        };
        let selections = self
            .grandfathered_mut(location)
            .take_with_loss_basis(take)?;
        pending.unmatched = pending.unmatched.checked_sub(take)?;
        pending.selected.extend(
            selections
                .into_iter()
                .map(|(selection, loss_basis)| Selected {
                    selection: selection.into(),
                    matched_by: MatchedBy::Method,
                    adjustment: None,
                    loss_basis,
                    grandfathered: true,
                    portfolio: None,
                }),
        );
        Ok(())
    }

    pub(in crate::ledger) fn take_grandfathered_move(
        &mut self,
        from: &CustodyId,
        quantity: Amount,
    ) -> Result<(Vec<OpenLot>, Amount), LedgerError> {
        let Some(location) = self.location(from) else {
            return Ok((Vec::new(), Amount::from_msats(0)));
        };
        let gf_avail = self.grandfathered_quantity(Some(&location));
        let gf_take = if gf_avail.value() < quantity.value() {
            gf_avail
        } else {
            quantity
        };
        let gf_lots = if gf_take.value().is_zero() {
            Vec::new()
        } else {
            self.grandfathered_mut(Some(location))
                .take_with_loss_basis(gf_take)?
                .into_iter()
                .map(|(selection, loss_basis)| part(selection, loss_basis))
                .collect::<Result<Vec<_>, _>>()?
        };
        Ok((gf_lots, quantity.checked_sub(gf_take)?))
    }

    pub(in crate::ledger) fn receive_grandfathered(
        &mut self,
        to: &CustodyId,
        lots: Vec<OpenLot>,
    ) -> Result<(), LedgerError> {
        if lots.is_empty() {
            return Ok(());
        }
        let Some(location) = self.location(to) else {
            return Ok(());
        };
        let pool = self.grandfathered_mut(Some(location));
        for lot in lots {
            pool.receive(lot)?;
        }
        Ok(())
    }
}
