#![doc = r" Dated gains policies: the policy in force from the beginning and each later policy from its cutover."]

use clams_ledger::{Amount, DateTime, Utc};

use super::{GainsPolicy, PolicyError};
use crate::{CustodyId, EventId};

#[doc = r" Satoshis of one acquisition's open lots the user assigns to one custody at a cutover from"]
#[doc = r" pool scope to custody scope, before the global rule allocates the rest."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustodyAllocation {
    custody: CustodyId,
    lot: EventId,
    quantity: Amount,
}

impl CustodyAllocation {
    #[doc = r" Validates a positive satoshi quantity at precision three. Whether the lot is open and the"]
    #[doc = r" custody holds that much is only known at the cutover."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`PolicyError::InvalidDesignation`] for a zero or wrongly scaled quantity."]
    pub fn try_new(
        custody: CustodyId,
        lot: EventId,
        quantity: Amount,
    ) -> Result<Self, PolicyError> {
        if quantity.precision() != 3 || quantity.value().is_zero() {
            return Err(PolicyError::InvalidDesignation(
                "each designated quantity is a positive number of satoshis with at most three decimals",
            ));
        }
        Ok(Self {
            custody,
            lot,
            quantity,
        })
    }

    #[doc = r" The custody that receives the units."]
    #[must_use]
    pub const fn custody(&self) -> &CustodyId {
        &self.custody
    }

    #[doc = r" The acquisition whose open lots, including loss-deferral pieces split from it, supply them."]
    #[must_use]
    pub const fn lot(&self) -> &EventId {
        &self.lot
    }

    #[doc = r" Satoshis assigned."]
    #[must_use]
    pub const fn quantity(&self) -> Amount {
        self.quantity
    }
}

#[doc = r" A policy that replaces the one before it at an instant."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cutover {
    at: DateTime<Utc>,
    policy: GainsPolicy,
    allocations: Vec<CustodyAllocation>,
}

impl Cutover {
    #[doc = r" `policy` applies to every event at or after `at`, with no custody allocations."]
    #[must_use]
    pub const fn new(at: DateTime<Utc>, policy: GainsPolicy) -> Self {
        Self {
            at,
            policy,
            allocations: Vec::new(),
        }
    }

    #[doc = r" The same cutover with the user's custody allocations, applied in the given order."]
    #[must_use]
    pub fn with_allocations(mut self, allocations: Vec<CustodyAllocation>) -> Self {
        self.allocations = allocations;
        self
    }

    #[doc = r" The instant from which the policy applies."]
    #[must_use]
    pub const fn at(&self) -> DateTime<Utc> {
        self.at
    }

    #[doc = r" The policy in force from `at`."]
    #[must_use]
    pub const fn policy(&self) -> &GainsPolicy {
        &self.policy
    }

    #[doc = r" Custody allocations applied first when this cutover moves pool scope to custody scope."]
    #[must_use]
    pub fn allocations(&self) -> &[CustodyAllocation] {
        &self.allocations
    }
}

#[doc = r" The gains policies of a history in time order: the first applies from the beginning and"]
#[doc = r" each later one from its cutover, so each event is settled under the policy in force at it."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PolicySchedule {
    first: GainsPolicy,
    later: Vec<Cutover>,
}

impl From<GainsPolicy> for PolicySchedule {
    #[doc = r" One policy for the whole history."]
    fn from(policy: GainsPolicy) -> Self {
        Self {
            first: policy,
            later: Vec::new(),
        }
    }
}

impl From<crate::SelectionPolicy> for PolicySchedule {
    #[doc = r" One selection policy over the whole pool in UTC for the whole history."]
    fn from(policy: crate::SelectionPolicy) -> Self {
        GainsPolicy::from(policy).into()
    }
}

impl PolicySchedule {
    #[doc = r" Validates that each cutover starts strictly after the one before it."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`PolicyError::CutoverOrder`] for cutovers out of order or at one instant."]
    pub fn try_new(first: GainsPolicy, later: Vec<Cutover>) -> Result<Self, PolicyError> {
        if later
            .windows(2)
            .any(|pair| matches!(pair, [earlier, next] if earlier.at >= next.at))
        {
            return Err(PolicyError::CutoverOrder);
        }
        Ok(Self { first, later })
    }

    #[doc = r" The policy in force from the beginning."]
    #[must_use]
    pub const fn first(&self) -> &GainsPolicy {
        &self.first
    }

    #[doc = r" Later policies in time order."]
    #[must_use]
    pub fn later(&self) -> &[Cutover] {
        &self.later
    }

    #[doc = r" The policy in force at `at`: the last whose cutover is at or before it."]
    #[must_use]
    pub fn at(&self, at: DateTime<Utc>) -> &GainsPolicy {
        self.later
            .iter()
            .rev()
            .find(|cutover| cutover.at <= at)
            .map_or(&self.first, |cutover| &cutover.policy)
    }

    #[doc = r" The first policy and the later cutovers in time order."]
    #[must_use]
    pub fn into_parts(self) -> (GainsPolicy, Vec<Cutover>) {
        (self.first, self.later)
    }

    #[doc = r" The policies in force at some instant from `start` to before `end`, in time order, each"]
    #[doc = r" with the instant it takes effect; `None` for the first policy, in force from the beginning."]
    pub fn in_force(
        &self,
        start: DateTime<Utc>,
        end: DateTime<Utc>,
    ) -> impl Iterator<Item = (Option<DateTime<Utc>>, &GainsPolicy)> {
        let opening = self
            .later
            .iter()
            .rev()
            .find(|cutover| cutover.at <= start)
            .map_or((None, &self.first), |cutover| {
                (Some(cutover.at), &cutover.policy)
            });
        std::iter::once(opening).chain(
            self.later
                .iter()
                .filter(move |cutover| cutover.at > start && cutover.at < end)
                .map(|cutover| (Some(cutover.at), &cutover.policy)),
        )
    }

    #[doc = r" Every policy in time order."]
    pub fn policies(&self) -> impl Iterator<Item = &GainsPolicy> {
        std::iter::once(&self.first).chain(self.later.iter().map(|cutover| &cutover.policy))
    }
}
