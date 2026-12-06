#![doc = r" Bounded owner-wide inventory with separate custody positions and transit."]

use crate::CustodyId;
use std::collections::{BTreeMap, BTreeSet};

use clams_ledger::Amount;

use crate::pool::Pool;
use crate::{
    Acquisition, Basis, CustodyBalance, EventId, EventKey, EvidenceRef, InventoryOrigin, LotError,
    LotTotals, OpenLot, OpeningInventory, PoolId, PoolScope, SelectionPolicy,
};

mod custody;
mod events;
mod opening;
mod payment;
mod transit;

#[doc = r" Pure owner-wide economic inventory with caller-asserted custody balances."]
#[doc = r""]
#[doc = r" Retains open lots, positive custody positions, bounded pending plans and their"]
#[doc = r" endpoint identity/order indexes, plus the last event key. Pending endpoint"]
#[doc = r" identities remain reserved; only the matching arrival can advance the cursor"]
#[doc = r" to the earliest pending arrival key."]
#[doc = r" Callers must retain the immutable input stream and disposal outcomes themselves."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inventory {
    scope: PoolScope,
    origin: InventoryOrigin,
    track_lots: bool,
    cursor: Option<EventKey>,
    pool: Pool,
    ids: BTreeSet<EventId>,
    positions: BTreeMap<CustodyId, Amount>,
    pending: BTreeMap<crate::TransferId, crate::PendingTransfer>,
    active_event_ids: BTreeSet<EventId>,
    arrivals: BTreeSet<EventKey>,
}

impl Inventory {
    #[doc = r" Starts from an explicit caller assertion of zero preceding inventory."]
    #[must_use]
    pub fn new(scope: PoolScope, policy: SelectionPolicy, reference: EvidenceRef) -> Self {
        let pool = Pool::new(policy, scope.zero_basis(), None);
        Self {
            scope,
            origin: InventoryOrigin::Inception { reference },
            track_lots: true,
            cursor: None,
            pool,
            ids: BTreeSet::new(),
            positions: BTreeMap::new(),
            pending: BTreeMap::new(),
            active_event_ids: BTreeSet::new(),
            arrivals: BTreeSet::new(),
        }
    }

    #[doc = r" Starts a custody-only tracker that validates order, custody balances and transit"]
    #[doc = r" without maintaining open economic lots, for folds whose events another ledger settles."]
    #[must_use]
    pub(crate) fn custody_only(
        scope: PoolScope,
        policy: SelectionPolicy,
        reference: EvidenceRef,
    ) -> Self {
        let mut inventory = Self::new(scope, policy, reference);
        inventory.track_lots = false;
        inventory
    }

    #[doc = r" Returns the caller-declared owner pool and asset units."]
    #[must_use]
    pub const fn scope(&self) -> &PoolScope {
        &self.scope
    }

    #[doc = r" Returns the explicitly selected economic lot policy."]
    #[must_use]
    pub const fn policy(&self) -> SelectionPolicy {
        self.pool.policy()
    }

    #[doc = r" Returns the caller's inception or opening completeness assertion."]
    #[must_use]
    pub const fn origin(&self) -> &InventoryOrigin {
        &self.origin
    }

    #[doc = r" Returns the inclusive key of the last accepted event or opening."]
    #[must_use]
    pub const fn cursor(&self) -> Option<&EventKey> {
        self.cursor.as_ref()
    }

    #[doc = r" Returns quantity, known basis subtotal and quantity with unknown basis."]
    #[must_use]
    pub fn totals(&self) -> LotTotals {
        self.pool.totals().clone()
    }

    #[doc = r" Streams current economic lots in acquisition-key order across all positions."]
    #[doc = r" Its exact remaining count is available without traversing or copying items."]
    pub fn open_lots(&self) -> impl ExactSizeIterator<Item = &OpenLot> {
        self.pool.lots()
    }

    #[doc = r" Streams positive custody positions in custody identifier order."]
    #[doc = r" Its exact remaining count is available without traversing or copying items."]
    pub fn custody_balances(&self) -> impl ExactSizeIterator<Item = CustodyBalance> + '_ {
        self.positions
            .iter()
            .map(|(custody_id, &quantity)| CustodyBalance {
                custody_id: custody_id.clone(),
                quantity,
            })
    }

    #[doc = r" Captures bounded current state with original acquisition facts intact."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`LotError::MissingCursor`] before any event or opening exists."]
    pub fn snapshot(&self, reference: EvidenceRef) -> Result<OpeningInventory, LotError> {
        Ok(OpeningInventory {
            scope: self.scope.clone(),
            policy: self.pool.policy(),
            reference,
            through: self.cursor.clone().ok_or(LotError::MissingCursor)?,
            lots: self.open_lots().cloned().collect(),
            positions: self.custody_balances().collect(),
            pending: self.pending_transfers().cloned().collect(),
        })
    }

    fn validate_event(&self, pool: &PoolId, key: &EventKey) -> Result<(), LotError> {
        if pool != self.scope.id() {
            return Err(LotError::PoolMismatch);
        }
        if self.cursor.as_ref().is_some_and(|cursor| key <= cursor)
            || self.arrivals.first().is_some_and(|arrival| key >= arrival)
        {
            return Err(LotError::OutOfOrder);
        }
        if self.active_event_ids.contains(key.id()) {
            return Err(LotError::DuplicateTransfer);
        }
        if self.ids.contains(key.id()) {
            return Err(LotError::DuplicateLot);
        }
        Ok(())
    }

    #[doc = r" Advances the causal cursor for an event whose entire disposal was a history gap."]
    pub(crate) fn advance_cursor(&mut self, pool: &PoolId, key: &EventKey) -> Result<(), LotError> {
        self.validate_event(pool, key)?;
        self.cursor = Some(key.clone());
        Ok(())
    }

    fn validate_acquisition(&self, acquisition: &Acquisition) -> Result<(), LotError> {
        if acquisition.pool() != self.scope.id() {
            return Err(LotError::PoolMismatch);
        }
        if let Basis::Known(basis) = acquisition.basis()
            && basis.precision() != self.scope.basis_precision()
        {
            return Err(LotError::InvalidBasisPrecision);
        }
        Ok(())
    }

    #[doc = r" Returns the exact positive balance at one custody, or zero when absent."]
    #[must_use]
    pub fn custody_quantity(&self, custody_id: &CustodyId) -> Amount {
        self.positions
            .get(custody_id)
            .copied()
            .unwrap_or(Amount::from_msats(0))
    }

    fn set_custody(&mut self, custody_id: CustodyId, quantity: Amount) {
        if quantity.value().is_zero() {
            self.positions.remove(&custody_id);
        } else {
            self.positions.insert(custody_id, quantity);
        }
    }
}
