#![doc = r" Signed proceeds: an amount realized net of selling expenses, which may be negative."]

use std::fmt;

use clams_ledger::Amount;

use super::{GainsError, SignedGain};
use crate::{Basis, EvidenceRef};

#[doc = r" An exact signed amount in one basis unit. Zero is always `NonNegative`."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignedAmount {
    #[doc = r" Zero or more."]
    NonNegative(Amount),
    #[doc = r" Strictly below zero, holding the magnitude."]
    Negative(Amount),
}

impl SignedAmount {
    #[doc = r" `minuend - subtrahend`, exactly."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`GainsError::Amount`] on a precision mismatch or overflow."]
    pub fn difference(minuend: Amount, subtrahend: Amount) -> Result<Self, GainsError> {
        Ok(match SignedGain::difference(minuend, subtrahend)? {
            SignedGain::Gain(amount) => Self::NonNegative(amount),
            SignedGain::Loss(amount) => Self::Negative(amount),
        })
    }

    #[doc = r" The absolute value."]
    #[must_use]
    pub const fn magnitude(self) -> Amount {
        match self {
            Self::NonNegative(amount) | Self::Negative(amount) => amount,
        }
    }

    #[doc = r" Exact sum of two signed amounts."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`GainsError::Amount`] on a precision mismatch or overflow."]
    pub fn checked_add(self, other: Self) -> Result<Self, GainsError> {
        match (self, other) {
            (Self::NonNegative(a), Self::NonNegative(b)) => {
                Ok(Self::NonNegative(a.checked_add(b)?))
            }
            (Self::Negative(a), Self::Negative(b)) => Ok(Self::with_sign(self, a.checked_add(b)?)),
            (Self::NonNegative(a), Self::Negative(b))
            | (Self::Negative(b), Self::NonNegative(a)) => Self::difference(a, b),
        }
    }

    #[doc = r" The gain or loss of these proceeds against `basis`."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`GainsError::Amount`] on a precision mismatch or overflow."]
    pub fn less(self, basis: Amount) -> Result<SignedGain, GainsError> {
        match self {
            Self::NonNegative(proceeds) => SignedGain::difference(proceeds, basis),
            Self::Negative(deficit) => Ok(SignedGain::Loss(deficit.checked_add(basis)?)),
        }
    }

    pub(super) fn with_sign(sign: Self, magnitude: Amount) -> Self {
        match sign {
            Self::Negative(_) if !magnitude.value().is_zero() => Self::Negative(magnitude),
            Self::NonNegative(_) | Self::Negative(_) => Self::NonNegative(magnitude),
        }
    }
}

impl fmt::Display for SignedAmount {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NonNegative(amount) => write!(formatter, "{amount}"),
            Self::Negative(amount) => write!(formatter, "-{amount}"),
        }
    }
}

#[doc = r" Known signed proceeds, or the evidence for why they are unknown."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProceedsValue {
    #[doc = r" Exact proceeds, negative when selling expenses exceed what was received."]
    Known(SignedAmount),
    #[doc = r" Proceeds are unknown for the referenced reason."]
    Unknown {
        #[doc = r" Why the proceeds are unknown."]
        reference: EvidenceRef,
    },
}

impl ProceedsValue {
    #[doc = r" The known value, if any."]
    #[must_use]
    pub const fn known(&self) -> Option<SignedAmount> {
        match self {
            Self::Known(amount) => Some(*amount),
            Self::Unknown { .. } => None,
        }
    }
}

impl From<Basis> for ProceedsValue {
    fn from(value: Basis) -> Self {
        match value {
            Basis::Known(amount) => Self::Known(SignedAmount::NonNegative(amount)),
            Basis::Unknown { reference } => Self::Unknown { reference },
        }
    }
}
