#![doc = r" Changing the gains policy at a cutover: settling the old policy's windows and carrying every lot into the new one."]
#![doc = r""]
#![doc = r" At a cutover every open window and period closes: disposals before it settle, final, with"]
#![doc = r" only the events before it, and a disposal after it matches, defers losses and averages only"]
#![doc = r" against events after it under the new policy. Lots carry over with their basis and"]
#![doc = r" acquisition time. Between two lot methods nothing is allocated. Into a pooled method the"]
#![doc = r" lots merge into the pooled position of each location; out of one, each location's pooled"]
#![doc = r" position becomes one lot with its average cost, held since its earliest acquisition. From"]
#![doc = r" pool scope to custody scope the lots are allocated to custodies (see `allocate`); from"]
#![doc = r" custody scope to pool scope they merge."]

mod allocate;
mod holders;

pub(super) use holders::Holders;

use std::collections::BTreeMap;

use clams_ledger::{DateTime, Utc};

use super::deferral::Deferred;
use super::holdings::Holder;
use super::position::Position;
use super::{GainsLedger, LedgerError, SettledDisposal, Settlement};
use crate::{Basis, CostMethod, Cutover, CutoverMode, OpenLot, SelectionScope, TransferId};

pub(super) type HeldLot = (Holder, OpenLot);
pub(super) type ScopedLots = (Vec<HeldLot>, Vec<HeldLot>);

#[doc = r" Every open lot with what holds it, and the transfers in transit even when nothing moves with"]
#[doc = r" them under pool scope."]
struct Held {
    lots: Vec<HeldLot>,
    transfers: Vec<TransferId>,
}

impl GainsLedger {
    #[doc = r" Applies every cutover at or before `at`, returning the disposals each one settled."]
    pub(super) fn cut_over_through(
        &mut self,
        at: DateTime<Utc>,
    ) -> Result<Vec<SettledDisposal>, LedgerError> {
        let mut settled = Vec::new();
        while self
            .upcoming
            .front()
            .is_some_and(|cutover| cutover.at() <= at)
        {
            let Some(cutover) = self.upcoming.pop_front() else {
                break;
            };
            settled.extend(self.advance(None, Settlement::Final)?);
            self.switch(&cutover)?;
        }
        Ok(settled)
    }

    fn switch(&mut self, cutover: &Cutover) -> Result<(), LedgerError> {
        let before = self.policy.scope();
        let Held { lots, transfers } = self.drain()?;
        let grandfathered = self.drain_grandfathered();
        let at = cutover.at();
        self.policy = cutover.policy().clone();
        self.since = Some(at);
        self.pooled.recent.clear();
        let all_grandfathered = cutover.mode() == CutoverMode::Segregate;
        let (active_lots, gf_lots) = if all_grandfathered {
            let mut combined = grandfathered.lots;
            combined.extend(lots);
            (Vec::new(), combined)
        } else {
            (lots, grandfathered.lots)
        };
        let mut all_transfers = transfers;
        for transfer in grandfathered.transfers {
            if !all_transfers.contains(&transfer) {
                all_transfers.push(transfer);
            }
        }
        let (active_lots, gf_lots) =
            self.re_scope(before, active_lots, gf_lots, at, cutover.allocations())?;
        if !self.tracks_holders() {
            self.holders = None;
        }
        self.load_grandfathered(gf_lots)?;
        self.load(active_lots, all_transfers)
    }

    fn re_scope(
        &mut self,
        before: SelectionScope,
        active_lots: Vec<HeldLot>,
        gf_lots: Vec<HeldLot>,
        at: DateTime<Utc>,
        allocations: &[crate::CustodyAllocation],
    ) -> Result<ScopedLots, LedgerError> {
        if active_lots.is_empty() && gf_lots.is_empty() {
            return Ok((active_lots, gf_lots));
        }
        match (before, self.policy.scope()) {
            (SelectionScope::Pool, SelectionScope::Custody) => {
                self.allocate(active_lots, gf_lots, at, allocations)
            }
            (SelectionScope::Custody, SelectionScope::Pool) => {
                if self.tracks_holders() && self.holders.is_none() {
                    self.holders = Some(Holders::from_lots(
                        active_lots
                            .iter()
                            .chain(gf_lots.iter())
                            .map(|(holder, lot)| (holder, lot)),
                    )?);
                }
                let pool_holder = |lots: Vec<(Holder, OpenLot)>| {
                    lots.into_iter()
                        .map(|(_, lot)| (Holder::Location(None), lot))
                        .collect()
                };
                Ok((pool_holder(active_lots), pool_holder(gf_lots)))
            }
            (SelectionScope::Pool, SelectionScope::Pool)
            | (SelectionScope::Custody, SelectionScope::Custody) => Ok((active_lots, gf_lots)),
        }
    }

    fn drain_grandfathered(&mut self) -> Held {
        let mut lots = Vec::new();
        let mut transfers = Vec::new();
        for (location, pool) in std::mem::take(&mut self.grandfathered) {
            for lot in pool.lots() {
                lots.push((Holder::Location(location.clone()), lot.clone()));
            }
        }
        for (transfer, moving) in std::mem::take(&mut self.grandfathered_transit) {
            for lot in moving {
                lots.push((Holder::Transit(transfer.clone()), lot));
            }
            transfers.push(transfer);
        }
        Held { lots, transfers }
    }

    fn load_grandfathered(&mut self, lots: Vec<(Holder, OpenLot)>) -> Result<(), LedgerError> {
        for (holder, lot) in lots {
            match holder {
                Holder::Location(location) => self.grandfathered_mut(location).receive(lot)?,
                Holder::Transit(transfer) => {
                    self.grandfathered_transit
                        .entry(transfer)
                        .or_default()
                        .push(lot);
                }
            }
        }
        Ok(())
    }

    #[doc = r" Whether the policy in force has pool scope and a later one custody scope, so the custody"]
    #[doc = r" of each unit must be known at that cutover."]
    pub(super) fn tracks_holders(&self) -> bool {
        self.policy.scope() == SelectionScope::Pool
            && self
                .upcoming
                .iter()
                .any(|cutover| cutover.policy().scope() == SelectionScope::Custody)
    }

    #[doc = r" Takes every open lot out of the old policy's pools, transit or pooled positions."]
    fn drain(&mut self) -> Result<Held, LedgerError> {
        let mut lots = Vec::new();
        let mut transfers = Vec::new();
        if self.pooled() {
            if self.policy.method() == CostMethod::PortfolioProportional {
                let remaining = self.portfolio.clone();
                self.position_mut(None).restate(&remaining)?;
            }
            for (location, position) in std::mem::take(&mut self.pooled.held) {
                for lot in position.into_lots()? {
                    lots.push((Holder::Location(location.clone()), lot));
                }
            }
            for (transfer, position) in std::mem::take(&mut self.pooled.moving) {
                for lot in position.into_lots()? {
                    lots.push((Holder::Transit(transfer.clone()), lot));
                }
                transfers.push(transfer);
            }
        } else {
            for (location, pool) in std::mem::take(&mut self.pools) {
                for lot in pool.lots() {
                    lots.push((Holder::Location(location.clone()), lot.clone()));
                }
            }
            for (transfer, moving) in std::mem::take(&mut self.transit) {
                for lot in moving {
                    lots.push((Holder::Transit(transfer.clone()), lot));
                }
                transfers.push(transfer);
            }
        }
        Ok(Held { lots, transfers })
    }

    #[doc = r" Puts the carried lots into the new policy's pools or pooled positions."]
    fn load(
        &mut self,
        lots: Vec<(Holder, OpenLot)>,
        transfers: Vec<TransferId>,
    ) -> Result<(), LedgerError> {
        if !self.pooled() {
            for transfer in transfers {
                self.transit.insert(transfer, Vec::new());
            }
            for (holder, lot) in lots {
                match holder {
                    Holder::Location(location) => self.pool_mut(location).receive(lot)?,
                    Holder::Transit(transfer) => {
                        self.transit.entry(transfer).or_default().push(lot);
                    }
                }
            }
            return Ok(());
        }
        self.deferred = Deferred::default();
        let zero = self.scope.zero_basis();
        let mut moving: BTreeMap<TransferId, Position> = transfers
            .into_iter()
            .map(|transfer| (transfer, Position::new(zero)))
            .collect();
        for (holder, lot) in lots {
            let acquisition = lot.acquisition().with_quantity_basis_and_loss_basis(
                lot.remaining_quantity(),
                lot.remaining_basis()?,
                lot.remaining_loss_basis()?,
            )?;
            match holder {
                Holder::Location(location) => self.position_mut(location).receive(&acquisition)?,
                Holder::Transit(transfer) => moving
                    .entry(transfer)
                    .or_insert_with(|| Position::new(zero))
                    .receive(&acquisition)?,
            }
        }
        self.pooled.moving = moving;
        if self.policy.method() == CostMethod::PortfolioProportional {
            self.portfolio = self.carried_cost()?;
        }
        Ok(())
    }

    #[doc = r" The total cost of every pooled position, unknown when any unit's basis is unknown."]
    fn carried_cost(&self) -> Result<Basis, LedgerError> {
        let mut total = self.scope.zero_basis();
        for position in self.pooled.held.values().chain(self.pooled.moving.values()) {
            if !position.unknown_quantity().value().is_zero() {
                return Ok(Basis::Unknown {
                    reference: crate::EvidenceRef::try_new("portfolio-cost-unknown:carried")?,
                });
            }
            total = total.checked_add(position.known_cost())?;
        }
        Ok(Basis::Known(total))
    }
}
