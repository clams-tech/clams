#![doc = r" Exact, nonnegative amounts with a declared decimal precision."]

use std::cmp::Ordering;
use std::fmt;

use thiserror::Error;

use crate::Decimal;
use crate::decimal::map_decimal_error;

#[doc = r" The greatest fractional precision supported by [`Amount`]."]
#[doc = r" Maximum supported decimal precision for exact ledger amounts."]
pub const MAX_PRECISION: u8 = 28;

#[doc = r" Millisatoshis in one satoshi."]
pub const MSATS_PER_SAT: u64 = 1_000;

#[doc = r" Converts whole satoshis to millisatoshis, or `None` when the product overflows `u64`."]
#[must_use]
pub const fn sats_to_msats(sats: u64) -> Option<u64> {
    sats.checked_mul(MSATS_PER_SAT)
}

#[doc = r" An exact, nonnegative quantity expressed at a fixed decimal precision."]
#[doc = r""]
#[doc = r" The stored decimal always has exactly [`Self::precision`] fractional digits."]
#[doc = r" Construction, addition, and subtraction never round. Only"]
#[doc = r" [`Self::parse_rounded`] rounds, and proportional allocation floors only when"]
#[doc = r" explicitly requested by [`Self::split_proportional_floor`]."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Amount {
    value: Decimal,
    precision: u8,
}

#[doc = r" An error encountered while constructing or calculating an [`Amount`]."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum AmountError {
    #[doc = r" The requested precision is greater than the decimal representation supports."]
    #[error("amount precision {precision} exceeds maximum precision {max_precision}")]
    UnsupportedPrecision {
        #[doc = r" Requested number of fractional decimal digits."]
        precision: u8,
        #[doc = r" Maximum supported number of fractional decimal digits."]
        max_precision: u8,
    },
    #[doc = r" A negative quantity was supplied."]
    #[error("amount must be nonnegative")]
    Negative,
    #[doc = r" Discarding digits to reach the declared precision would change the value."]
    #[error("amount scale {scale} exceeds declared precision {precision}")]
    ScaleExceeded {
        #[doc = r" Number of fractional digits supplied."]
        scale: u32,
        #[doc = r" Maximum number of fractional digits permitted for this amount."]
        precision: u8,
    },
    #[doc = r" The exact fixed-scale value is outside the decimal representation's range."]
    #[error("amount overflows decimal representation at precision {precision}")]
    Overflow {
        #[doc = r" Declared precision of the attempted result."]
        precision: u8,
    },
    #[doc = r" An exact scaled quantity does not fit the signed 128-bit decimal mantissa."]
    #[error("amount mantissa at precision {precision} is out of range: {source}")]
    MantissaOutOfRange {
        #[doc = r" Declared precision of the attempted result."]
        precision: u8,
        #[doc = r" Failed integer conversion."]
        #[source]
        source: std::num::TryFromIntError,
    },
    #[doc = r" Arithmetic was attempted on amounts with different declared precisions."]
    #[error("amount precision mismatch: left is {left}, right is {right}")]
    PrecisionMismatch {
        #[doc = r" Precision of the left operand."]
        left: u8,
        #[doc = r" Precision of the right operand."]
        right: u8,
    },
    #[doc = r" Subtraction would produce a negative amount."]
    #[error("amount subtraction would produce a negative value")]
    Underflow,
    #[doc = r" A proportional split requires a positive total."]
    #[error("proportion total must be positive")]
    ZeroProportionTotal,
    #[doc = r" The selected proportion exceeds the total."]
    #[error("proportion taken exceeds total")]
    ProportionExceedsTotal,
    #[doc = r" The supplied text is not a plain decimal number."]
    #[error("invalid amount: {message}")]
    Parse {
        #[doc = r" Description of the invalid syntax."]
        message: String,
    },
}

impl Amount {
    #[doc = r" Constructs an amount at `precision`, accepting only lossless removal of"]
    #[doc = r" trailing fractional zeroes."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`AmountError::UnsupportedPrecision`] for precision above 28,"]
    #[doc = r" [`AmountError::Negative`] for a negative value,"]
    #[doc = r" [`AmountError::ScaleExceeded`] if reducing the scale would discard a"]
    #[doc = r" non-zero digit, or [`AmountError::Overflow`] if adding the declared"]
    #[doc = r" fractional zeroes cannot be represented exactly."]
    pub fn new(value: Decimal, precision: u8) -> Result<Self, AmountError> {
        validate_precision(precision)?;

        if value.is_sign_negative() && !value.is_zero() {
            return Err(AmountError::Negative);
        }

        let source_scale = value.scale();
        let target_scale = u32::from(precision);
        let mantissa = value.mantissa();
        let factor = power_of_ten(source_scale.abs_diff(target_scale));

        let mantissa = match source_scale.cmp(&target_scale) {
            Ordering::Greater => match (mantissa.checked_rem(factor), mantissa.checked_div(factor))
            {
                (Some(0), Some(quotient)) => quotient,
                _ => {
                    return Err(AmountError::ScaleExceeded {
                        scale: source_scale,
                        precision,
                    });
                }
            },
            Ordering::Less => mantissa
                .checked_mul(factor)
                .ok_or(AmountError::Overflow { precision })?,
            Ordering::Equal => mantissa,
        };

        from_fixed_mantissa(mantissa, precision)
    }

    #[doc = r" Parses a plain decimal amount at `precision` without rounding."]
    #[doc = r""]
    #[doc = r" An optional leading `+` or `-` is accepted. At least one digit is"]
    #[doc = r" required, and at most one decimal point is permitted. Whitespace,"]
    #[doc = r" separators, and exponent notation are rejected. Fractional zeroes past"]
    #[doc = r" the declared precision are accepted because discarding them is lossless."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns a typed [`AmountError`] if the text is malformed, negative,"]
    #[doc = r" over-precise, outside the representable range, or the precision is above"]
    #[doc = r" 28."]
    pub fn parse(encoded: &str, precision: u8) -> Result<Self, AmountError> {
        validate_precision(precision)?;
        let exact = exact_decimal_text(encoded, precision)?;
        let value = Decimal::from_str_exact(exact)
            .map_err(|error| amount_parse_error(&error, precision))?;
        Self::new(value, precision)
    }

    #[doc = r" Parses a plain decimal amount with any scale up to 28 and rounds it to"]
    #[doc = r" `precision`, with midpoints rounded away from zero."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns the [`Self::parse`] errors for malformed or negative text, more"]
    #[doc = r" than 28 significant fractional digits, a value outside the representable"]
    #[doc = r" range, or a precision above 28."]
    pub fn parse_rounded(encoded: &str, precision: u8) -> Result<Self, AmountError> {
        validate_precision(precision)?;
        let exact = exact_decimal_text(encoded, MAX_PRECISION)?;
        let value = Decimal::from_str_exact(exact)
            .map_err(|error| amount_parse_error(&error, precision))?;
        let rounded = value.round_dp_midpoint_away(u32::from(precision));
        Self::new(rounded, precision)
    }

    #[doc = r" Constructs an amount denominated in satoshis with three fractional"]
    #[doc = r" digits, from a whole number of satoshis."]
    #[must_use]
    pub fn from_sats(sats: u64) -> Self {
        let mut value = Decimal::from(sats);
        value.rescale(3);
        Self {
            value,
            precision: 3,
        }
    }

    #[doc = r" Constructs an amount denominated in satoshis with three fractional"]
    #[doc = r" digits, from a whole number of millisatoshis."]
    #[must_use]
    pub fn from_msats(msats: u64) -> Self {
        Self {
            value: Decimal::from_i128_with_scale(i128::from(msats), 3),
            precision: 3,
        }
    }

    #[doc = r" Constructs zero at `precision`."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`AmountError::UnsupportedPrecision`] if `precision` is above"]
    #[doc = r" 28."]
    pub fn zero(precision: u8) -> Result<Self, AmountError> {
        validate_precision(precision)?;
        from_fixed_mantissa(0, precision)
    }

    #[doc = r" Constructs an amount from a signed 128-bit mantissa and declared precision."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`AmountError`] for negative mantissa, precision above 28, or overflow."]
    pub fn from_mantissa(mantissa: i128, precision: u8) -> Result<Self, AmountError> {
        validate_precision(precision)?;
        if mantissa < 0 {
            return Err(AmountError::Negative);
        }
        from_fixed_mantissa(mantissa, precision)
    }

    #[doc = r" Returns the exact decimal value, including its declared scale."]
    #[must_use]
    pub const fn value(self) -> Decimal {
        self.value
    }

    #[doc = r" Returns the number of fractional decimal digits declared for this amount."]
    #[must_use]
    pub const fn precision(self) -> u8 {
        self.precision
    }

    #[doc = r" Adds two amounts exactly."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`AmountError::PrecisionMismatch`] when the declared precisions"]
    #[doc = r" differ or [`AmountError::Overflow`] when the exact sum is outside the"]
    #[doc = r" decimal representation's range."]
    pub fn checked_add(self, other: Self) -> Result<Self, AmountError> {
        self.require_same_precision(other)?;
        let mantissa = self
            .value
            .mantissa()
            .checked_add(other.value.mantissa())
            .ok_or(AmountError::Overflow {
                precision: self.precision,
            })?;
        from_fixed_mantissa(mantissa, self.precision)
    }

    #[doc = r" Subtracts one amount from another exactly."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`AmountError::PrecisionMismatch`] when the declared precisions"]
    #[doc = r" differ or [`AmountError::Underflow`] when the result would be negative."]
    pub fn checked_sub(self, other: Self) -> Result<Self, AmountError> {
        self.require_same_precision(other)?;
        let left = self.value.mantissa();
        let right = other.value.mantissa();
        let difference = left.checked_sub(right).ok_or(AmountError::Underflow)?;
        if difference < 0 {
            return Err(AmountError::Underflow);
        }

        from_fixed_mantissa(difference, self.precision)
    }

    const fn require_same_precision(self, other: Self) -> Result<(), AmountError> {
        if self.precision != other.precision {
            return Err(AmountError::PrecisionMismatch {
                left: self.precision,
                right: other.precision,
            });
        }
        Ok(())
    }
}

impl fmt::Display for Amount {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{value:.precision$}",
            value = self.value,
            precision = usize::from(self.precision)
        )
    }
}

const fn validate_precision(precision: u8) -> Result<(), AmountError> {
    if precision > MAX_PRECISION {
        return Err(AmountError::UnsupportedPrecision {
            precision,
            max_precision: MAX_PRECISION,
        });
    }
    Ok(())
}

fn amount_parse_error(error: &AmountError, precision: u8) -> AmountError {
    if let AmountError::Overflow { .. } = error {
        AmountError::Overflow { precision }
    } else if let AmountError::Parse { message } = error {
        parse_error(message)
    } else {
        error.clone()
    }
}

pub(crate) fn from_fixed_mantissa(mantissa: i128, precision: u8) -> Result<Amount, AmountError> {
    let value = rust_decimal::Decimal::try_from_i128_with_scale(mantissa, u32::from(precision))
        .map_err(|error| map_decimal_error(&error, precision))?;
    Ok(Amount {
        value: Decimal::from_i128_with_scale(value.mantissa(), value.scale()),
        precision,
    })
}

const fn power_of_ten(exponent: u32) -> i128 {
    10_i128.pow(exponent)
}


mod text;
use text::{exact_decimal_text, parse_error};

mod allocation;
