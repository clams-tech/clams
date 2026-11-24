#![doc = r" Lot selection order by cost rank and policy."]

use std::cmp::Ordering;
use std::num::NonZeroU128;

use clams_ledger::Amount;

use super::Pool;
use crate::{Basis, EventKey, LotError, OpenLot, SelectionPolicy};

pub(crate) type Take<'a> = (&'a EventKey, &'a OpenLot, Amount);

#[doc = r" Net proceeds per disposed unit for tax-optimized classification."]
#[derive(Debug, Clone, Copy)]
pub(crate) enum DisposalPrice {
    #[doc = r" Net proceeds are strictly negative, so every known-basis lot realizes a loss."]
    Negative,
    #[doc = r" Nonnegative proceeds over disposed units, in the same units as lot basis over quantity."]
    NonNegative(u128, NonZeroU128),
}

#[doc = r" Position of one lot in the cost-ranked index used by HIFO and LOFO."]
#[doc = r""]
#[doc = r" The rank depends only on the lot's original basis and quantity, which never"]
#[doc = r" change while the lot is open, so partial consumption never moves an entry."]
#[derive(Debug, Clone)]
pub(crate) struct CostRank {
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

#[doc = r" A lot's original basis over its original quantity, or `None` for unknown basis."]
fn unit_cost(lot: &OpenLot) -> Option<(u128, NonZeroU128)> {
    let acquisition = lot.acquisition();
    match acquisition.basis() {
        Basis::Known(basis) => {
            NonZeroU128::new(acquisition.quantity().value().mantissa().unsigned_abs())
                .map(|quantity| (basis.value().mantissa().unsigned_abs(), quantity))
        }
        Basis::Unknown { .. } => None,
    }
}

impl CostRank {
    fn new(lot: &OpenLot, policy: SelectionPolicy) -> Self {
        Self {
            unit_cost: unit_cost(lot),
            highest_first: policy == SelectionPolicy::Hifo,
            key: lot.acquisition().key().clone(),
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
    if let (Some(lhs), Some(rhs)) = (
        left.0.checked_mul(right.1.get()),
        right.0.checked_mul(left.1.get()),
    ) {
        return lhs.cmp(&rhs);
    }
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

impl Pool {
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
    pub(crate) fn select_takes(&self, quantity: Amount) -> Result<Vec<Take<'_>>, LotError> {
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
            self.push_take(&mut takes, &mut remaining, key, lot)?;
        }
        if !remaining.value().is_zero() {
            return Err(LotError::InsufficientInventory);
        }
        Ok(takes)
    }

    #[doc = r" Plans taking the rest of `remaining`, or all of `lot` when it holds less."]
    fn push_take<'pool>(
        &self,
        takes: &mut Vec<Take<'pool>>,
        remaining: &mut Amount,
        key: &'pool EventKey,
        lot: &'pool OpenLot,
    ) -> Result<(), LotError> {
        if takes.len() >= self.max_selections {
            return Err(LotError::SelectionLimit);
        }
        let take = if remaining.value() < lot.remaining_quantity().value() {
            *remaining
        } else {
            lot.remaining_quantity()
        };
        takes.push((key, lot, take));
        *remaining = remaining.checked_sub(take)?;
        Ok(())
    }

    #[doc = r" Plans taking `quantity` in tax-optimized order at the disposal's `price` per unit:"]
    #[doc = r" short-term losses, long-term losses, short-term break-even, long-term break-even,"]
    #[doc = r" long-term gains, short-term gains, then unknown-basis lots, each class in this pool's"]
    #[doc = r" order. In a HIFO pool that is the largest loss or smallest gain per unit first."]
    pub(crate) fn optimized_takes(
        &self,
        quantity: Amount,
        price: DisposalPrice,
        long_term: impl Fn(&OpenLot) -> bool,
    ) -> Result<Vec<Take<'_>>, LotError> {
        let mut buckets: [Vec<(&EventKey, &OpenLot)>; 7] = Default::default();
        for (key, lot) in self.selection_order() {
            let class = tax_class(unit_cost(lot), price, long_term(lot));
            if let Some(bucket) = buckets.get_mut(class) {
                bucket.push((key, lot));
            }
        }
        let mut remaining = quantity;
        let mut takes = Vec::new();
        for bucket in buckets {
            for (key, lot) in bucket {
                if remaining.value().is_zero() {
                    return Ok(takes);
                }
                self.push_take(&mut takes, &mut remaining, key, lot)?;
            }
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
                if takes.len() >= self.max_selections {
                    return Err(LotError::SelectionLimit);
                }
                takes.push((key, lot, take));
            }
        }
        Ok(takes)
    }
}

fn tax_class(cost: Option<(u128, NonZeroU128)>, price: DisposalPrice, long_term: bool) -> usize {
    let Some(cost) = cost else {
        return 6;
    };
    let ordering = match price {
        DisposalPrice::Negative => Ordering::Greater,
        DisposalPrice::NonNegative(total, units) => compare_ratios(cost, (total, units)),
    };
    match (ordering, long_term) {
        (Ordering::Greater, false) => 0,
        (Ordering::Greater, true) => 1,
        (Ordering::Equal, false) => 2,
        (Ordering::Equal, true) => 3,
        (Ordering::Less, true) => 4,
        (Ordering::Less, false) => 5,
    }
}

