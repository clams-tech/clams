#![doc = "Clams-owned fixed-precision decimal wrapper encapsulating `rust_decimal`."]

use std::fmt;
use std::iter::Sum;
use std::str::FromStr;

use rust_decimal::RoundingStrategy;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::AmountError;

#[doc = "Exact fixed-point base-10 decimal value."]
#[repr(transparent)]
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Decimal(rust_decimal::Decimal);

impl Decimal {
    #[doc = "Zero decimal value."]
    pub const ZERO: Self = Self(rust_decimal::Decimal::ZERO);

    #[doc = "One decimal value."]
    pub const ONE: Self = Self(rust_decimal::Decimal::ONE);

    #[doc = "Maximum representable decimal value."]
    pub const MAX: Self = Self(rust_decimal::Decimal::MAX);

    #[doc = "Minimum representable decimal value."]
    pub const MIN: Self = Self(rust_decimal::Decimal::MIN);

    #[doc = "Negative one decimal value."]
    pub const NEGATIVE_ONE: Self = Self(rust_decimal::Decimal::NEGATIVE_ONE);

    #[doc = "Constructs a decimal from a signed 64-bit integer and fractional scale."]
    #[must_use]
    pub fn new(num: i64, scale: u32) -> Self {
        Self(rust_decimal::Decimal::new(num, scale))
    }

    #[doc = "Constructs a decimal from a 128-bit mantissa and fractional scale."]
    #[must_use]
    pub fn from_i128_with_scale(num: i128, scale: u32) -> Self {
        Self(rust_decimal::Decimal::from_i128_with_scale(num, scale))
    }

    #[doc = "Constructs a decimal from a 128-bit mantissa and fractional scale when representable."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns [`AmountError`] if the scale exceeds 28 or the mantissa overflows 96 bits."]
    pub fn try_from_i128_with_scale(num: i128, scale: u32) -> Result<Self, AmountError> {
        let precision = u8::try_from(scale).unwrap_or(u8::MAX);
        rust_decimal::Decimal::try_from_i128_with_scale(num, scale)
            .map(Self)
            .map_err(|error| map_decimal_error(&error, precision))
    }

    #[doc = "Parses an exact decimal string without rounding."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns [`AmountError`] if the text is invalid or overflows."]
    pub fn from_str_exact(text: &str) -> Result<Self, AmountError> {
        rust_decimal::Decimal::from_str_exact(text)
            .map(Self)
            .map_err(|error| map_decimal_error(&error, 0))
    }

    #[doc = "Returns the signed 96-bit mantissa as a 128-bit integer."]
    #[must_use]
    pub const fn mantissa(self) -> i128 {
        self.0.mantissa()
    }

    #[doc = "Returns the number of fractional digits."]
    #[must_use]
    pub const fn scale(self) -> u32 {
        self.0.scale()
    }

    #[doc = "Returns whether this value equals zero."]
    #[must_use]
    pub const fn is_zero(self) -> bool {
        self.0.is_zero()
    }

    #[doc = "Returns whether the sign bit is negative."]
    #[must_use]
    pub const fn is_sign_negative(self) -> bool {
        self.0.is_sign_negative()
    }

    #[doc = "Sets whether this decimal is negative."]
    pub fn set_sign_negative(&mut self, negative: bool) {
        self.0.set_sign_negative(negative);
    }

    #[doc = "Rescales the decimal in place to `scale` fractional digits."]
    pub fn rescale(&mut self, scale: u32) {
        self.0.rescale(scale);
    }

    #[doc = "Returns this decimal with trailing fractional zeroes stripped."]
    #[must_use]
    pub fn normalize(self) -> Self {
        Self(self.0.normalize())
    }

    #[doc = "Returns the absolute value of this decimal."]
    #[must_use]
    pub fn abs(self) -> Self {
        Self(self.0.abs())
    }

    #[doc = "Returns the fractional part of this decimal, retaining its sign."]
    #[must_use]
    pub fn fract(self) -> Self {
        Self(self.0.fract())
    }

    #[doc = "Adds two decimals, returning `None` on overflow."]
    #[must_use]
    pub fn checked_add(self, other: Self) -> Option<Self> {
        self.0.checked_add(other.0).map(Self)
    }

    #[doc = "Subtracts `other` from `self`, returning `None` on overflow."]
    #[must_use]
    pub fn checked_sub(self, other: Self) -> Option<Self> {
        self.0.checked_sub(other.0).map(Self)
    }

    #[doc = "Multiplies two decimals, returning `None` on overflow."]
    #[must_use]
    pub fn checked_mul(self, other: Self) -> Option<Self> {
        self.0.checked_mul(other.0).map(Self)
    }

    #[doc = "Divides `self` by `other`, returning `None` on zero divisor or overflow."]
    #[must_use]
    pub fn checked_div(self, other: Self) -> Option<Self> {
        self.0.checked_div(other.0).map(Self)
    }

    #[doc = "Computes the remainder of `self` divided by `other`, returning `None` on zero divisor."]
    #[must_use]
    pub fn checked_rem(self, other: Self) -> Option<Self> {
        self.0.checked_rem(other.0).map(Self)
    }

    #[doc = "Rounds to `dp` fractional digits using midpoint-away-from-zero."]
    #[must_use]
    pub fn round_dp_midpoint_away(self, dp: u32) -> Self {
        Self(
            self.0
                .round_dp_with_strategy(dp, RoundingStrategy::MidpointAwayFromZero),
        )
    }

    #[doc = "Rounds to `dp` fractional digits using midpoint-to-nearest-even (banker's rounding)."]
    #[must_use]
    pub fn round_dp_midpoint_nearest_even(self, dp: u32) -> Self {
        Self(
            self.0
                .round_dp_with_strategy(dp, RoundingStrategy::MidpointNearestEven),
        )
    }
}

pub(crate) fn map_decimal_error(error: &rust_decimal::Error, precision: u8) -> AmountError {
    match error {
        rust_decimal::Error::ExceedsMaximumPossibleValue
        | rust_decimal::Error::LessThanMinimumPossibleValue
        | rust_decimal::Error::Underflow => AmountError::Overflow { precision },
        rust_decimal::Error::ErrorString(_)
        | rust_decimal::Error::ScaleExceedsMaximumPrecision(_)
        | rust_decimal::Error::ConversionTo(_) => AmountError::Parse {
            message: error.to_string(),
        },
    }
}

impl fmt::Debug for Decimal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.0, formatter)
    }
}

impl fmt::Display for Decimal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, formatter)
    }
}

impl FromStr for Decimal {
    type Err = AmountError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        rust_decimal::Decimal::from_str(text)
            .map(Self)
            .map_err(|error| map_decimal_error(&error, 0))
    }
}

impl From<u8> for Decimal {
    fn from(value: u8) -> Self {
        Self(rust_decimal::Decimal::from(value))
    }
}

impl From<u16> for Decimal {
    fn from(value: u16) -> Self {
        Self(rust_decimal::Decimal::from(value))
    }
}

impl From<u32> for Decimal {
    fn from(value: u32) -> Self {
        Self(rust_decimal::Decimal::from(value))
    }
}

impl From<u64> for Decimal {
    fn from(value: u64) -> Self {
        Self(rust_decimal::Decimal::from(value))
    }
}

impl From<i32> for Decimal {
    fn from(value: i32) -> Self {
        Self(rust_decimal::Decimal::from(value))
    }
}

impl From<i64> for Decimal {
    fn from(value: i64) -> Self {
        Self(rust_decimal::Decimal::from(value))
    }
}

impl TryFrom<i128> for Decimal {
    type Error = AmountError;

    fn try_from(value: i128) -> Result<Self, Self::Error> {
        Self::try_from_i128_with_scale(value, 0)
    }
}

impl TryFrom<u128> for Decimal {
    type Error = AmountError;

    fn try_from(value: u128) -> Result<Self, Self::Error> {
        let signed = i128::try_from(value).map_err(|source| AmountError::MantissaOutOfRange {
            precision: 0,
            source,
        })?;
        Self::try_from_i128_with_scale(signed, 0)
    }
}

impl Sum for Decimal {
    fn sum<I: Iterator<Item = Self>>(iter: I) -> Self {
        Self(iter.map(|item| item.0).sum())
    }
}

impl Serialize for Decimal {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Decimal {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer)?
            .parse()
            .map_err(serde::de::Error::custom)
    }
}
