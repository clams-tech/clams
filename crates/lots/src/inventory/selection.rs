#![doc = r" Lot selection order by cost rank and policy."]

use std::cmp::Ordering;
use std::num::NonZeroU128;

use clams_ledger::Amount;

use super::Inventory;
use crate::{Basis, EventKey, LotError, OpenLot, SelectionPolicy};

type Take<'a> = (&'a EventKey, &'a OpenLot, Amount);

#[doc = r" Position of one lot in the cost-ranked index used by HIFO and LOFO."]
#[doc = r""]
#[doc = r" The rank depends only on the lot's original basis and quantity, which never"]
#[doc = r" change while the lot is open, so partial consumption never moves an entry."]
#[derive(Debug, Clone)]
pub(super) struct CostRank {
    unit_cost: Option<(u128, NonZeroU128)>,
    highest_first: bool,
    key: EventKey,
}

impl PartialEq for CostRank {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for CostRank {}

impl CostRank {
    fn new(lot: &OpenLot, policy: SelectionPolicy) -> Self {
        let acquisition = lot.acquisition();
        let unit_cost = match acquisition.basis() {
            Basis::Known(basis) => {
                NonZeroU128::new(acquisition.quantity().value().mantissa().unsigned_abs())
                    .map(|quantity| (basis.value().mantissa().unsigned_abs(), quantity))
            }
            Basis::Unknown { .. } => None,
        };
        Self {
            unit_cost,
            highest_first: policy == SelectionPolicy::Hifo,
            key: acquisition.key().clone(),
        }
    }
}

impl Ord for CostRank {
    fn cmp(&self, other: &Self) -> Ordering {
        self.highest_first
            .cmp(&other.highest_first)
            .then_with(|| cost_order(self, other))
            .then_with(|| self.key.cmp(&other.key))
    }
}

fn cost_order(left: &CostRank, right: &CostRank) -> Ordering {
    match (left.unit_cost, right.unit_cost) {
        (Some(left_cost), Some(right_cost)) => {
            let ascending = compare_ratios(left_cost, right_cost);
            if left.highest_first {
                ascending.reverse()
            } else {
                ascending
            }
        }
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

impl PartialOrd for CostRank {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[doc = r" Exactly compares `left.0 / left.1` with `right.0 / right.1` for positive"]
#[doc = r" denominators using the continued-fraction expansion, so it never overflows."]
fn compare_ratios(mut left: (u128, NonZeroU128), mut right: (u128, NonZeroU128)) -> Ordering {
    let mut flipped = false;
    loop {
        let whole = (left.0 / left.1).cmp(&(right.0 / right.1));
        let rests = (
            NonZeroU128::new(left.0 % left.1),
            NonZeroU128::new(right.0 % right.1),
        );
        let order = match (whole, rests) {
            (Ordering::Equal, (None, None)) => Ordering::Equal,
            (Ordering::Equal, (None, Some(_))) => Ordering::Less,
            (Ordering::Equal, (Some(_), None)) => Ordering::Greater,
            (Ordering::Equal, (Some(left_rest), Some(right_rest))) => {
                left = (left.1.get(), left_rest);
                right = (right.1.get(), right_rest);
                flipped = !flipped;
                continue;
            }
            (decided, _) => decided,
        };
        return if flipped { order.reverse() } else { order };
    }
}

impl Inventory {
    pub(super) fn insert_lot(&mut self, lot: OpenLot) {
        if self.is_cost_ranked() {
            self.ranked.insert(CostRank::new(&lot, self.policy));
        }
        self.lots.insert(lot.acquisition().key().clone(), lot);
    }

    pub(super) fn remove_lot(&mut self, key: &EventKey) {
        if let Some(lot) = self.lots.remove(key) {
            self.ranked.remove(&CostRank::new(&lot, self.policy));
        }
    }

    fn is_cost_ranked(&self) -> bool {
        matches!(self.policy, SelectionPolicy::Hifo | SelectionPolicy::Lofo)
    }

    #[doc = r" Lots in the order the policy consumes them; no sorting happens per call."]
    fn selection_order(&self) -> Box<dyn Iterator<Item = (&EventKey, &OpenLot)> + '_> {
        match self.policy {
            SelectionPolicy::Fifo | SelectionPolicy::AverageCost => Box::new(self.lots.iter()),
            SelectionPolicy::Lifo => Box::new(self.lots.iter().rev()),
            SelectionPolicy::Hifo | SelectionPolicy::Lofo => Box::new(
                self.ranked
                    .iter()
                    .filter_map(|rank| self.lots.get_key_value(&rank.key)),
            ),
        }
    }

    #[doc = r" Plans the quantity taken from each lot, in consumption order."]
    pub(super) fn select_takes(&self, quantity: Amount) -> Result<Vec<Take<'_>>, LotError> {
        match self.policy {
            SelectionPolicy::AverageCost => self.pro_rata_takes(quantity),
            SelectionPolicy::Fifo
            | SelectionPolicy::Lifo
            | SelectionPolicy::Hifo
            | SelectionPolicy::Lofo => self.ordered_takes(quantity),
        }
    }

    fn ordered_takes(&self, quantity: Amount) -> Result<Vec<Take<'_>>, LotError> {
        let mut remaining = quantity;
        let mut takes = Vec::new();
        for (key, lot) in self.selection_order() {
            if remaining.value().is_zero() {
                break;
            }
            if takes.len() >= self.limits.max_selections() {
                return Err(LotError::SelectionLimit);
            }
            let take = if remaining.value() < lot.remaining_quantity().value() {
                remaining
            } else {
                lot.remaining_quantity()
            };
            takes.push((key, lot, take));
            remaining = remaining.checked_sub(take)?;
        }
        if !remaining.value().is_zero() {
            return Err(LotError::InsufficientInventory);
        }
        Ok(takes)
    }

    #[doc = r" Takes `floor(T * C_i / Q) - floor(T * C_(i-1) / Q)` from the i-th lot in key"]
    #[doc = r" order, where `C_i` is the cumulative remaining quantity and `Q` the pool total."]
    #[doc = r" Each take is at most its lot's quantity, and the takes sum to exactly `T`."]
    fn pro_rata_takes(&self, quantity: Amount) -> Result<Vec<Take<'_>>, LotError> {
        let mut takes = Vec::new();
        let mut cumulative = Amount::from_msats(0);
        let mut taken_before = Amount::from_msats(0);
        for (key, lot) in self.selection_order() {
            cumulative = cumulative.checked_add(lot.remaining_quantity())?;
            let taken_through = quantity
                .split_proportional_floor(cumulative, self.totals.quantity)?
                .0;
            let take = taken_through.checked_sub(taken_before)?;
            taken_before = taken_through;
            if !take.value().is_zero() {
                if takes.len() >= self.limits.max_selections() {
                    return Err(LotError::SelectionLimit);
                }
                takes.push((key, lot, take));
            }
        }
        Ok(takes)
    }
}

