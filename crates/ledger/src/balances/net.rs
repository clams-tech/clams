#![doc = r" Net balance on one entry side."]

use crate::{Amount, AmountError, EntrySide};

#[doc = r" An exact net balance expressed independently of an account's normal side."]
#[doc = r""]
#[doc = r" Zero has no debit or credit side, so contradictory zero states cannot be"]
#[doc = r" represented."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NetBalance {
    pub(super) side: Option<EntrySide>,
    pub(super) amount: Amount,
}

impl NetBalance {
    #[doc = r" Constructs a balance, canonicalizing zero to have no side."]
    #[must_use]
    pub fn new(side: EntrySide, amount: Amount) -> Self {
        Self {
            side: (!amount.value().is_zero()).then_some(side),
            amount,
        }
    }

    #[doc = r" Normalizes exact debit and credit totals into one net amount."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns an [`AmountError`] when the totals use different precisions."]
    pub fn from_totals(debits: Amount, credits: Amount) -> Result<Self, AmountError> {
        if debits.precision() != credits.precision() {
            return Err(AmountError::PrecisionMismatch {
                left: debits.precision(),
                right: credits.precision(),
            });
        }
        if debits == credits {
            return Ok(Self {
                side: None,
                amount: Amount::zero(debits.precision())?,
            });
        }
        if debits.value() > credits.value() {
            debits
                .checked_sub(credits)
                .map(|amount| Self::new(EntrySide::Debit, amount))
        } else {
            credits
                .checked_sub(debits)
                .map(|amount| Self::new(EntrySide::Credit, amount))
        }
    }

    #[doc = r" Adds two net positions without changing their precision or rounding."]
    #[doc = r""]
    #[doc = r" Opposing positions cancel before any addition of magnitudes. Exact"]
    #[doc = r" cancellation preserves precision and has no debit or credit side."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`AmountError::PrecisionMismatch`] for different precisions,"]
    #[doc = r" including zero positions, or an overflow for an unrepresentable sum."]
    pub fn checked_add(self, other: Self) -> Result<Self, AmountError> {
        if self.amount.precision() != other.amount.precision() {
            return Err(AmountError::PrecisionMismatch {
                left: self.amount.precision(),
                right: other.amount.precision(),
            });
        }
        match (self.side, other.side) {
            (None, _) => Ok(other),
            (_, None) => Ok(self),
            (Some(left), Some(right)) => {
                if left == right {
                    return self
                        .amount
                        .checked_add(other.amount)
                        .map(|amount| Self::new(left, amount));
                }
                match left {
                    EntrySide::Debit => Self::from_totals(self.amount, other.amount),
                    EntrySide::Credit => Self::from_totals(other.amount, self.amount),
                }
            }
        }
    }

    #[doc = r" Returns the side of a non-zero amount, or `None` for zero."]
    #[must_use]
    pub const fn side(self) -> Option<EntrySide> {
        self.side
    }

    #[doc = r" Returns the nonnegative magnitude, including a fixed-precision zero."]
    #[must_use]
    pub const fn amount(self) -> Amount {
        self.amount
    }

    #[doc = r" Returns whether this net amount is zero."]
    #[must_use]
    pub const fn is_zero(self) -> bool {
        self.side.is_none()
    }
}

#[doc = r" Raw debit and credit movement totals."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MovementTotals {
    pub(super) debits: Amount,
    pub(super) credits: Amount,
    pub(super) net: NetBalance,
}

impl MovementTotals {
    #[doc = r" Returns the raw debit total."]
    #[must_use]
    pub const fn debits(self) -> Amount {
        self.debits
    }

    #[doc = r" Returns the raw credit total."]
    #[must_use]
    pub const fn credits(self) -> Amount {
        self.credits
    }

    #[doc = r" Returns debit movement net of credit movement."]
    #[must_use]
    pub const fn net(self) -> NetBalance {
        self.net
    }
}
