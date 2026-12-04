#![doc = r" Bounded exact nonnegative ratios, independent of units and report policy."]

use std::num::NonZeroU128;

use thiserror::Error;

use crate::amount::from_fixed_mantissa;
use crate::{Amount, AmountError, MAX_PRECISION};

#[doc = r" A reduced nonnegative fraction with a positive denominator."]
#[doc = r""]
#[doc = r" Both components fit `u128`; zero is always `0/1`. Callers supply consistent"]
#[doc = r" units: a ratio representing an amount uses that amount's physical unit, not"]
#[doc = r" its integer minor units. Arithmetic cross-cancels before multiplication and"]
#[doc = r" never rounds. An exact reduced component outside `u128` is an error."]
#[doc = r" Operations allocate no memory and use bounded integer Euclidean arithmetic."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ExactRatio {
    numerator: u128,
    denominator: NonZeroU128,
}

#[doc = r" Failure to construct, calculate, or explicitly round an exact ratio."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum RatioError {
    #[doc = r" A fraction denominator or a divisor ratio was zero."]
    #[error("exact ratio denominator must be positive")]
    ZeroDenominator,
    #[doc = r" An exact intermediate reduced component cannot fit `u128`."]
    #[error("exact ratio exceeds bounded u128 representation")]
    Overflow,
    #[doc = r" The requested fixed-precision amount cannot represent the result."]
    #[error(transparent)]
    Amount(#[from] AmountError),
}

impl ExactRatio {
    #[doc = r" Constructs and reduces a fraction, retaining its exact value."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`RatioError::ZeroDenominator`] if `denominator` is zero."]
    pub fn new(numerator: u128, denominator: u128) -> Result<Self, RatioError> {
        let denominator = NonZeroU128::new(denominator).ok_or(RatioError::ZeroDenominator)?;
        let divisor = gcd(numerator, denominator);
        Ok(Self {
            numerator: numerator / divisor,
            denominator: NonZeroU128::new(denominator.get() / divisor)
                .ok_or(RatioError::ZeroDenominator)?,
        })
    }

    #[doc = r" Converts an amount exactly in its physical unit, preserving its value."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`RatioError::ZeroDenominator`] only if the decimal scale"]
    #[doc = r" denominator were zero, which a valid amount precision rules out."]
    pub fn from_amount(amount: Amount) -> Result<Self, RatioError> {
        let numerator = amount.value().mantissa().unsigned_abs();
        let denominator = 10_u128.pow(u32::from(amount.precision()));
        Self::new(numerator, denominator)
    }

    #[doc = r" Returns the numerator of the reduced fraction."]
    #[must_use]
    pub const fn numerator(self) -> u128 {
        self.numerator
    }

    #[doc = r" Returns the strictly positive denominator of the reduced fraction."]
    #[must_use]
    pub const fn denominator(self) -> u128 {
        self.denominator.get()
    }

    #[doc = r" Multiplies exactly after cancelling numerator/denominator factors."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`RatioError::Overflow`] if a reduced result component exceeds"]
    #[doc = r" `u128`, even when a later operation could reduce it to a smaller value."]
    pub fn checked_mul(self, other: Self) -> Result<Self, RatioError> {
        let left_cancel = gcd(self.numerator, other.denominator);
        let right_cancel = gcd(other.numerator, self.denominator);
        let numerator = (self.numerator / left_cancel)
            .checked_mul(other.numerator / right_cancel)
            .ok_or(RatioError::Overflow)?;
        let denominator = (self.denominator.get() / right_cancel)
            .checked_mul(other.denominator.get() / left_cancel)
            .ok_or(RatioError::Overflow)?;
        Self::new(numerator, denominator)
    }

    #[doc = r" Divides exactly by a strictly positive ratio."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`RatioError::ZeroDenominator`] for division by zero, or"]
    #[doc = r" [`RatioError::Overflow`] when the reduced result cannot fit `u128`."]
    pub fn checked_div(self, other: Self) -> Result<Self, RatioError> {
        self.checked_mul(Self::new(other.denominator.get(), other.numerator)?)
    }

    #[doc = r" Explicitly floors the physical value to an amount at `precision`."]
    #[doc = r""]
    #[doc = r" The discarded fraction is strictly less than one declared minor unit."]
    #[doc = r" No other method rounds. The caller owns the rounding policy and should"]
    #[doc = r" retain this exact ratio when its fractional remainder matters."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`RatioError::Amount`] for unsupported precision or an amount"]
    #[doc = r" outside its 96-bit mantissa capacity. Returns [`RatioError::Overflow`]"]
    #[doc = r" if the cross-cancelled scaling numerator exceeds `u128`, even if its"]
    #[doc = r" quotient would fit an amount. This is a bounded representation, not"]
    #[doc = r" arbitrary-precision arithmetic or a full-range multiplication/division."]
    pub fn floor_to_amount(self, precision: u8) -> Result<Amount, RatioError> {
        if precision > MAX_PRECISION {
            return Err(AmountError::UnsupportedPrecision {
                precision,
                max_precision: MAX_PRECISION,
            }
            .into());
        }
        let scaled = self.checked_mul(Self::new(10_u128.pow(u32::from(precision)), 1)?)?;
        let minor_units = scaled.numerator / scaled.denominator;
        let mantissa = i128::try_from(minor_units)
            .map_err(|source| AmountError::MantissaOutOfRange { precision, source })?;
        Ok(from_fixed_mantissa(mantissa, precision)?)
    }
}

fn gcd(left: u128, right: NonZeroU128) -> NonZeroU128 {
    let mut divisor = right;
    let mut remainder = left % divisor;
    while let Some(next) = NonZeroU128::new(remainder) {
        remainder = divisor.get() % next;
        divisor = next;
    }
    divisor
}

