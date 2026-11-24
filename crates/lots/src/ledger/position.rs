#![doc = r" Pooled positions of the average methods: one quantity and cost per location, never per lot."]

use std::collections::{BTreeMap, VecDeque};

use clams_ledger::Amount;

use super::entry::{Entry, Pending, Selected};
use super::{GainsLedger, LedgerError, MatchedBy, SettledDisposal, Settlement};
use crate::realized_gains::{RowSelection, RowSource};
use crate::{
    Acquisition, Basis, CostMethod, CustodyId, EventId, EventKey, EvidenceRef, LotError, OpenLot,
    SelectionPolicy, TransferId,
};

#[doc = r" Known-basis units with their total cost, and unknown-basis parts in acquisition order."]
#[doc = r""]
#[doc = r" Taking `T` of `Q` units takes `floor(T * U / Q)` unknown-basis units, earliest part first,"]
#[doc = r" and the rest from the known-basis units at their average cost, rounded down; the units"]
#[doc = r" left keep the rest of the cost, so taking every unit takes the whole cost."]
#[derive(Debug, Clone)]
pub(super) struct Position {
    known_quantity: Amount,
    known_cost: Amount,
    unknown_quantity: Amount,
    #[doc = r" Unknown-basis parts by acquisition; the `None` part is a carried period basis that"]
    #[doc = r" names no acquisition and precedes every acquisition."]
    unknown: BTreeMap<Option<EventKey>, (Amount, EvidenceRef)>,
    #[doc = r" The earliest acquisition received since the position was last empty: the identity and"]
    #[doc = r" held time of the position when a cutover turns it into lots."]
    earliest: Option<Acquisition>,
}

impl Position {
    pub(super) fn new(zero_basis: Amount) -> Self {
        Self {
            known_quantity: Amount::from_msats(0),
            known_cost: zero_basis,
            unknown_quantity: Amount::from_msats(0),
            unknown: BTreeMap::new(),
            earliest: None,
        }
    }

    pub(super) fn quantity(&self) -> Result<Amount, LedgerError> {
        Ok(self.known_quantity.checked_add(self.unknown_quantity)?)
    }

    pub(super) const fn unknown_quantity(&self) -> Amount {
        self.unknown_quantity
    }

    pub(super) const fn known_cost(&self) -> Amount {
        self.known_cost
    }

    pub(super) fn receive(&mut self, acquisition: &Acquisition) -> Result<(), LedgerError> {
        self.hold_since(acquisition);
        match acquisition.basis() {
            Basis::Known(cost) => {
                self.known_quantity = self.known_quantity.checked_add(acquisition.quantity())?;
                self.known_cost = self.known_cost.checked_add(*cost)?;
                Ok(())
            }
            Basis::Unknown { reference } => self.add_unknown(
                Some(acquisition.key().clone()),
                acquisition.quantity(),
                reference,
            ),
        }
    }

    fn hold_since(&mut self, acquisition: &Acquisition) {
        if self
            .earliest
            .as_ref()
            .is_none_or(|earliest| acquisition.key() < earliest.key())
        {
            self.earliest = Some(acquisition.clone());
        }
    }

    fn add_unknown(
        &mut self,
        key: Option<EventKey>,
        quantity: Amount,
        reference: &EvidenceRef,
    ) -> Result<(), LedgerError> {
        self.unknown_quantity = self.unknown_quantity.checked_add(quantity)?;
        let part = self
            .unknown
            .entry(key)
            .or_insert_with(|| (Amount::from_msats(0), reference.clone()));
        part.0 = part.0.checked_add(quantity)?;
        Ok(())
    }

    #[doc = r" Takes `quantity` units as their own position, failing when fewer are held."]
    pub(super) fn take(&mut self, quantity: Amount) -> Result<Self, LedgerError> {
        let total = self.quantity()?;
        if total.value() < quantity.value() {
            return Err(LotError::InsufficientInventory.into());
        }
        let zero = Amount::zero(self.known_cost.precision())?;
        let mut taken = Self::new(zero);
        if quantity.value().is_zero() {
            return Ok(taken);
        }
        taken.earliest.clone_from(&self.earliest);
        if quantity == total {
            self.earliest = None;
        }
        let (unknown, _) = self
            .unknown_quantity
            .split_proportional_floor(quantity, total)?;
        let known = quantity.checked_sub(unknown)?;
        let cost = if known.value().is_zero() {
            zero
        } else if known == self.known_quantity {
            self.known_cost
        } else {
            self.known_cost
                .split_proportional_floor(known, self.known_quantity)?
                .0
        };
        self.known_quantity = self.known_quantity.checked_sub(known)?;
        self.known_cost = if quantity == total {
            zero
        } else {
            self.known_cost.checked_sub(cost)?
        };
        taken.known_quantity = known;
        taken.known_cost = cost;
        let mut wanted = unknown;
        while !wanted.value().is_zero() {
            let Some(mut part) = self.unknown.first_entry() else {
                return Err(LotError::InsufficientInventory.into());
            };
            let (available, reference) = part.get().clone();
            let key = part.key().clone();
            let share = if available.value() <= wanted.value() {
                part.remove();
                available
            } else {
                part.get_mut().0 = available.checked_sub(wanted)?;
                wanted
            };
            taken.add_unknown(key, share, &reference)?;
            wanted = wanted.checked_sub(share)?;
        }
        self.unknown_quantity = self.unknown_quantity.checked_sub(unknown)?;
        Ok(taken)
    }

    pub(super) fn merge(&mut self, other: Self) -> Result<(), LedgerError> {
        if let Some(earliest) = &other.earliest {
            self.hold_since(earliest);
        }
        self.known_quantity = self.known_quantity.checked_add(other.known_quantity)?;
        self.known_cost = self.known_cost.checked_add(other.known_cost)?;
        for (key, (quantity, reference)) in other.unknown {
            self.add_unknown(key, quantity, &reference)?;
        }
        Ok(())
    }

    #[doc = r" Adds a disallowed loss to the known cost of the units held now and acquired later."]
    pub(super) fn add_cost(&mut self, amount: Amount) -> Result<(), LedgerError> {
        self.known_cost = self.known_cost.checked_add(amount)?;
        Ok(())
    }

    #[doc = r" Restates every held unit at one carried total basis, known or unknown."]
    pub(super) fn restate(&mut self, carried: &Basis) -> Result<(), LedgerError> {
        let quantity = self.quantity()?;
        let earliest = self.earliest.take();
        *self = Self::new(Amount::zero(self.known_cost.precision())?);
        self.earliest = earliest;
        if quantity.value().is_zero() {
            return Ok(());
        }
        match carried {
            Basis::Known(cost) => {
                self.known_quantity = quantity;
                self.known_cost = *cost;
                Ok(())
            }
            Basis::Unknown { reference } => self.add_unknown(None, quantity, reference),
        }
    }

    #[doc = r" The position as at most two lots held since its earliest acquisition: one with the known"]
    #[doc = r" units at their total cost under that acquisition's identity, one with the unknown units and"]
    #[doc = r" the earliest unknown part's evidence, under that identity suffixed `~unknown` when both exist."]
    pub(super) fn into_lots(self) -> Result<Vec<OpenLot>, LedgerError> {
        let Some(earliest) = self.earliest else {
            return if self.quantity()?.value().is_zero() {
                Ok(Vec::new())
            } else {
                Err(LedgerError::CutoverInventory)
            };
        };
        let mut lots = Vec::with_capacity(2);
        if !self.known_quantity.value().is_zero() {
            lots.push(OpenLot::try_new(
                earliest
                    .with_quantity_and_basis(self.known_quantity, Basis::Known(self.known_cost))?,
                self.known_quantity,
            )?);
        }
        if let Some((_, (_, reference))) = self.unknown.into_iter().next() {
            let acquisition = if lots.is_empty() {
                earliest
            } else {
                earliest.with_id(EventId::try_new(&format!(
                    "{}~unknown",
                    earliest.key().id().as_str()
                ))?)
            };
            lots.push(OpenLot::try_new(
                acquisition
                    .with_quantity_and_basis(self.unknown_quantity, Basis::Unknown { reference })?,
                self.unknown_quantity,
            )?);
        }
        Ok(lots)
    }

    #[doc = r" At most one known-basis row and one unknown-basis row, the latter with the earliest"]
    #[doc = r" unknown part's evidence."]
    pub(super) fn into_rows(self) -> Vec<RowSelection> {
        let mut rows = Vec::with_capacity(2);
        if !self.known_quantity.value().is_zero() {
            rows.push(RowSelection {
                source: RowSource::Pool,
                quantity: self.known_quantity,
                basis: Basis::Known(self.known_cost),
            });
        }
        if let Some((_, (_, reference))) = self.unknown.into_iter().next() {
            rows.push(RowSelection {
                source: RowSource::Pool,
                quantity: self.unknown_quantity,
                basis: Basis::Unknown { reference },
            });
        }
        rows
    }
}

#[doc = r" Pooled positions by location and in transit, and the recent acquisitions loss deferral"]
#[doc = r" counts as replacements."]
#[derive(Debug, Default)]
pub(super) struct Pooled {
    pub(super) held: BTreeMap<Option<CustodyId>, Position>,
    pub(super) moving: BTreeMap<TransferId, Position>,
    #[doc = r" Calendar day, evidence and quantity of acquisitions inside the deferral window."]
    pub(super) recent: VecDeque<(i64, EvidenceRef, Amount)>,
}

impl GainsLedger {
    #[doc = r" Whether the method costs disposals against pooled positions instead of lots."]
    pub(super) const fn pooled(&self) -> bool {
        matches!(
            self.policy.method(),
            CostMethod::Select(SelectionPolicy::AverageCost)
                | CostMethod::PeriodicAverage(_)
                | CostMethod::PortfolioProportional
        )
    }

    pub(super) fn position_mut(&mut self, location: Option<CustodyId>) -> &mut Position {
        let zero = self.scope.zero_basis();
        self.pooled
            .held
            .entry(location)
            .or_insert_with(|| Position::new(zero))
    }

    #[doc = r" Total quantity of every pooled position, held or in transit."]
    pub(super) fn pooled_holdings(&self) -> Result<Amount, LedgerError> {
        let mut total = Amount::from_msats(0);
        for position in self.pooled.held.values().chain(self.pooled.moving.values()) {
            total = total.checked_add(position.quantity()?)?;
        }
        Ok(total)
    }

    #[doc = r" Settles one event against pooled positions; `rest` holds the later events of its bucket."]
    pub(super) fn process_pooled(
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
                if let Some(moved) = self.take_position(&from, quantity)? {
                    self.position_mut(self.location(&to)).merge(moved)?;
                }
            }
            Entry::Departed {
                transfer,
                from,
                quantity,
            } => {
                let moved = self
                    .take_position(&from, quantity)?
                    .unwrap_or_else(|| Position::new(self.scope.zero_basis()));
                self.pooled.moving.insert(transfer, moved);
            }
            Entry::Arrived { transfer, to } => {
                let moved = self
                    .pooled
                    .moving
                    .remove(&transfer)
                    .ok_or(LedgerError::MissingTransfer)?;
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
    pub(super) fn take_pooled(&mut self, pending: &mut Pending) -> Result<(), LedgerError> {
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
            }));
        Ok(())
    }
}
