#![doc = r" Holdings report rows and gains."]

use super::{HoldingsContext, HoldingsError, HoldingsValuation};
use crate::ReportStatus;
use clams_ledger::{Amount, Decimal};
use clams_lots::{
    Basis, CustodyBalance, EventKey, InventoryOrigin, OpenLot, PendingTransfer, PoolScope,
    SelectionPolicy,
};

#[doc = r" Exact unrealized difference; calculated zero is always `Gain(0)`."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoldingGain {
    #[doc = r" Nonnegative value minus remaining basis."]
    Gain(Amount),
    #[doc = r" Strictly positive remaining basis minus value."]
    Loss(Amount),
}
impl HoldingGain {
    pub(super) fn difference(value: Amount, basis: Amount) -> Result<Self, HoldingsError> {
        if value.value() >= basis.value() {
            Ok(Self::Gain(value.checked_sub(basis)?))
        } else {
            Ok(Self::Loss(basis.checked_sub(value)?))
        }
    }
}

#[doc = r" One original acquisition and its unconsumed economic holding."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoldingRow {
    pub(super) lot: OpenLot,
    pub(super) basis: Basis,
    pub(super) value: Option<Amount>,
    pub(super) gain: Option<HoldingGain>,
}
impl HoldingRow {
    #[doc = r" Original acquisition identity, time, custody, evidence and remaining quantity."]
    #[must_use]
    pub const fn lot(&self) -> &OpenLot {
        &self.lot
    }
    #[doc = r" Exact remaining basis or retained unknown-basis evidence."]
    #[must_use]
    pub const fn basis(&self) -> &Basis {
        &self.basis
    }
    #[doc = r" Allocated whole-pool value, absent when valuation was not supplied."]
    #[must_use]
    pub const fn value(&self) -> Option<Amount> {
        self.value
    }
    #[doc = r" Unrealized difference only when both basis and value are known."]
    #[must_use]
    pub const fn gain(&self) -> Option<HoldingGain> {
        self.gain
    }
}

#[doc = r" Whole-pool totals conditional on the retained supporting-history coverage."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoldingsTotals {
    pub(super) quantity: Amount,
    pub(super) known_basis: Amount,
    pub(super) unknown_basis_quantity: Amount,
    pub(super) custody_quantity: Amount,
    pub(super) in_transit_quantity: Amount,
    pub(super) total_value: Option<Amount>,
    pub(super) unknown_basis_value: Option<Amount>,
    pub(super) known_gain: Option<HoldingGain>,
    pub(super) known_gain_quantity: Amount,
}
impl HoldingsTotals {
    #[doc = r" Entire remaining quantity, including principal in transit."]
    #[must_use]
    pub const fn quantity(&self) -> Amount {
        self.quantity
    }
    #[doc = r" Known remaining-basis subtotal; unknown quantity is excluded."]
    #[must_use]
    pub const fn known_basis(&self) -> Amount {
        self.known_basis
    }
    #[doc = r" Quantity whose remaining basis is unknown."]
    #[must_use]
    pub const fn unknown_basis_quantity(&self) -> Amount {
        self.unknown_basis_quantity
    }
    #[doc = r" Quantity in actual custody positions."]
    #[must_use]
    pub const fn custody_quantity(&self) -> Amount {
        self.custody_quantity
    }
    #[doc = r" Separate principal in transit; already included in total quantity."]
    #[must_use]
    pub const fn in_transit_quantity(&self) -> Amount {
        self.in_transit_quantity
    }
    #[doc = r" Explicit total value; absent even for an empty pool unless supplied."]
    #[must_use]
    pub const fn total_value(&self) -> Option<Amount> {
        self.total_value
    }
    #[doc = r" Allocated value for quantity with unknown basis; absent without valuation."]
    #[must_use]
    pub const fn unknown_basis_value(&self) -> Option<Amount> {
        self.unknown_basis_value
    }
    #[doc = r" Gain subtotal over known-basis rows only; absent without valuation."]
    #[must_use]
    pub const fn known_gain(&self) -> Option<HoldingGain> {
        self.known_gain
    }
    #[doc = r" Percentage return over known-basis holdings (`known_gain / known_basis * 100`), rounded to 2 decimal places."]
    #[doc = r""]
    #[doc = r" Returns `None` without valuation or when `known_basis` is zero."]
    #[must_use]
    pub fn known_return_percent(&self) -> Option<Decimal> {
        let (magnitude, is_loss) = match self.known_gain? {
            HoldingGain::Gain(amount) => (amount, false),
            HoldingGain::Loss(amount) => (amount, true),
        };
        crate::percentage::return_percent(magnitude, is_loss, self.known_basis)
    }
    #[doc = r" Quantity represented by known gain; zero when valuation is absent."]
    #[must_use]
    pub const fn known_gain_quantity(&self) -> Amount {
        self.known_gain_quantity
    }
}

#[doc = r" Immutable owned holdings facts; no custody-specific economic basis is inferred."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoldingsReport {
    pub(super) scope: PoolScope,
    pub(super) policy: SelectionPolicy,
    pub(super) origin: InventoryOrigin,
    pub(super) cursor: Option<EventKey>,
    pub(super) context: HoldingsContext,
    pub(super) valuation: Option<HoldingsValuation>,
    pub(super) total_rows: usize,
    pub(super) rows: Vec<HoldingRow>,
    pub(super) custody: Vec<CustodyBalance>,
    pub(super) pending: Vec<PendingTransfer>,
    pub(super) totals: HoldingsTotals,
}
impl HoldingsReport {
    #[doc = r" Total number of open lots in the snapshot, including lots outside a selected page."]
    #[must_use]
    pub const fn total_rows(&self) -> usize {
        self.total_rows
    }
    #[doc = r" Authoritative inventory owner pool and exact units."]
    #[must_use]
    pub const fn scope(&self) -> &PoolScope {
        &self.scope
    }
    #[doc = r" Inventory economic selection policy."]
    #[must_use]
    pub const fn policy(&self) -> SelectionPolicy {
        self.policy
    }
    #[doc = r" Explicit inventory inception or opening assertion."]
    #[must_use]
    pub const fn origin(&self) -> &InventoryOrigin {
        &self.origin
    }
    #[doc = r" Last applied inclusive event cursor; absent before inception activity."]
    #[must_use]
    pub const fn cursor(&self) -> Option<&EventKey> {
        self.cursor.as_ref()
    }
    #[doc = r" Cutoff, immutable snapshot evidence and supporting history coverage."]
    #[must_use]
    pub const fn context(&self) -> &HoldingsContext {
        &self.context
    }
    #[doc = r" Validated optional whole-pool valuation assertion and evidence."]
    #[must_use]
    pub const fn valuation(&self) -> Option<&HoldingsValuation> {
        self.valuation.as_ref()
    }
    #[doc = r" Remaining economic lots in inventory FIFO order."]
    #[must_use]
    pub fn rows(&self) -> &[HoldingRow] {
        &self.rows
    }
    #[doc = r" Actual custody quantities in custody identity order."]
    #[must_use]
    pub fn custody(&self) -> &[CustodyBalance] {
        &self.custody
    }
    #[doc = r" Unapplied transfer plans with arrival strictly after cutoff."]
    #[must_use]
    pub fn pending(&self) -> &[PendingTransfer] {
        &self.pending
    }
    #[doc = r" Whole-pool exact totals and conditional gain subtotal."]
    #[must_use]
    pub const fn totals(&self) -> &HoldingsTotals {
        &self.totals
    }
    #[doc = r" Supporting-history status, independent of valuation availability or basis gaps."]
    #[must_use]
    pub fn history_status(&self) -> ReportStatus {
        self.context.coverage.status()
    }
}
