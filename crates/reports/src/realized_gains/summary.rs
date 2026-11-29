#![doc = r" Realized gains totals."]

use super::{DisposalGains, GainRow, GainsError, ProceedsValue, SignedAmount, SignedGain};
use clams_ledger::{Amount, Decimal};
use clams_lots::Basis;

#[doc = r" Known subtotals and explicit missing quantities; completeness is on the report."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GainsTotals {
    quantity: Amount,
    known_basis: Amount,
    known_proceeds: SignedAmount,
    valued_basis: Amount,
    valued_proceeds: SignedAmount,
    unknown_basis_quantity: Amount,
    unknown_proceeds_quantity: Amount,
    unvalued_quantity: Amount,
    selection_count: u64,
    disposal_count: u64,
}
impl GainsTotals {
    pub(super) fn zero(precision: u8) -> Result<Self, GainsError> {
        let zero = Amount::zero(precision)?;
        Ok(Self {
            quantity: Amount::from_msats(0),
            known_basis: zero,
            known_proceeds: SignedAmount::NonNegative(zero),
            valued_basis: zero,
            valued_proceeds: SignedAmount::NonNegative(zero),
            unknown_basis_quantity: Amount::from_msats(0),
            unknown_proceeds_quantity: Amount::from_msats(0),
            unvalued_quantity: Amount::from_msats(0),
            selection_count: 0,
            disposal_count: 0,
        })
    }
    pub(super) fn add(&mut self, disposal: &DisposalGains) -> Result<(), GainsError> {
        self.disposal_count = self
            .disposal_count
            .checked_add(1)
            .ok_or(GainsError::Limit)?;
        for row in disposal.rows() {
            self.add_row(row)?;
        }
        Ok(())
    }

    fn add_row(&mut self, row: &GainRow) -> Result<(), GainsError> {
        self.selection_count = self
            .selection_count
            .checked_add(1)
            .ok_or(GainsError::Limit)?;
        let quantity = row.selection().quantity;
        self.quantity = self.quantity.checked_add(quantity)?;
        self.add_known_values(row, quantity)?;
        self.add_valuation(row, quantity)?;
        Ok(())
    }

    fn add_known_values(&mut self, row: &GainRow, quantity: Amount) -> Result<(), GainsError> {
        match &row.selection().basis {
            Basis::Known(basis) => self.known_basis = self.known_basis.checked_add(*basis)?,
            Basis::Unknown { .. } => {
                self.unknown_basis_quantity = self.unknown_basis_quantity.checked_add(quantity)?;
            }
        }
        match row.proceeds() {
            ProceedsValue::Known(proceeds) => {
                self.known_proceeds = self.known_proceeds.checked_add(*proceeds)?;
            }
            ProceedsValue::Unknown { .. } => {
                self.unknown_proceeds_quantity =
                    self.unknown_proceeds_quantity.checked_add(quantity)?;
            }
        }
        Ok(())
    }

    fn add_valuation(&mut self, row: &GainRow, quantity: Amount) -> Result<(), GainsError> {
        match (&row.selection().basis, row.proceeds()) {
            (Basis::Known(basis), ProceedsValue::Known(proceeds)) => {
                self.valued_basis = self.valued_basis.checked_add(*basis)?;
                self.valued_proceeds = self.valued_proceeds.checked_add(*proceeds)?;
            }
            (Basis::Unknown { .. }, _) | (_, ProceedsValue::Unknown { .. }) => {
                self.unvalued_quantity = self.unvalued_quantity.checked_add(quantity)?;
            }
        }
        Ok(())
    }
    #[doc = r" Total selected Bitcoin quantity, including fee dispositions."]
    #[must_use]
    pub const fn quantity(&self) -> Amount {
        self.quantity
    }
    #[doc = r" Known selected cost, including selections whose proceeds are missing."]
    #[must_use]
    pub const fn known_basis(&self) -> Amount {
        self.known_basis
    }
    #[doc = r" Known proceeds, including selections whose cost is missing."]
    #[must_use]
    pub const fn known_proceeds(&self) -> SignedAmount {
        self.known_proceeds
    }
    #[doc = r" Difference for fully valued selections of either leg; never a complete-total claim."]
    #[doc = r" # Errors"]
    #[doc = r" Returns an exact arithmetic error if internal precision invariants fail."]
    pub fn known_gain(&self) -> Result<SignedGain, GainsError> {
        self.valued_proceeds.less(self.valued_basis)
    }
    #[doc = r" Percentage return over fully valued selections (`known_gain / valued_basis * 100`), rounded to 2 decimal places."]
    #[doc = r""]
    #[doc = r" Returns `None` when `valued_basis` is zero."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns an exact arithmetic error if internal precision invariants fail."]
    pub fn known_return_percent(&self) -> Result<Option<Decimal>, GainsError> {
        let (magnitude, is_loss) = match self.known_gain()? {
            SignedGain::Gain(amount) => (amount, false),
            SignedGain::Loss(amount) => (amount, true),
        };
        Ok(crate::percentage::return_percent(
            magnitude,
            is_loss,
            self.valued_basis,
        ))
    }
    #[doc = r" Quantity with unknown selected basis."]
    #[must_use]
    pub const fn unknown_basis_quantity(&self) -> Amount {
        self.unknown_basis_quantity
    }
    #[doc = r" Quantity with unknown allocated proceeds."]
    #[must_use]
    pub const fn unknown_proceeds_quantity(&self) -> Amount {
        self.unknown_proceeds_quantity
    }
    #[doc = r" Quantity missing either or both values, counted once."]
    #[must_use]
    pub const fn unvalued_quantity(&self) -> Amount {
        self.unvalued_quantity
    }
    #[doc = r" Number of selected acquisition matches."]
    #[must_use]
    pub const fn selection_count(&self) -> u64 {
        self.selection_count
    }
    #[doc = r" Number of disposition legs."]
    #[must_use]
    pub const fn disposal_count(&self) -> u64 {
        self.disposal_count
    }
}
