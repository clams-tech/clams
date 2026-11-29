#![doc = "Exact percentage return calculation shared by realized-gains and holdings totals."]

use clams_ledger::{Amount, Decimal};

#[doc = "Multiplier converting a ratio into hundredths of a percent (`100 * 10^2`)."]
const HUNDREDTHS_OF_PERCENT: i128 = 10_000;

#[doc = "Largest nonnegative mantissa representable by `Decimal` (`2^96 - 1`)."]
const MAX_DECIMAL_MANTISSA: i128 = Decimal::MAX.mantissa();

#[doc = "Computes `gain / basis * 100` rounded half-to-even to 2 decimal places."]
#[doc = ""]
#[doc = "Returns `None` when `basis` is zero, precisions differ, or the ratio exceeds `Decimal` bounds."]
pub(crate) fn return_percent(
    gain_magnitude: Amount,
    is_loss: bool,
    basis: Amount,
) -> Option<Decimal> {
    if basis.value().is_zero() || gain_magnitude.precision() != basis.precision() {
        return None;
    }
    let numerator = gain_magnitude.value().mantissa().checked_abs()?;
    let denominator = basis.value().mantissa().checked_abs()?;
    let scaled = numerator.checked_mul(HUNDREDTHS_OF_PERCENT)?;
    let quotient = scaled.checked_div(denominator)?;
    let remainder = scaled.checked_rem(denominator)?;
    let complement = denominator.checked_sub(remainder)?;
    let round_up = i128::from(
        remainder > complement || (remainder == complement && quotient.checked_rem(2)? != 0),
    );
    let hundredths = quotient.checked_add(round_up)?;
    if hundredths > MAX_DECIMAL_MANTISSA {
        return None;
    }
    let signed = if is_loss && hundredths > 0 {
        hundredths.checked_neg()?
    } else {
        hundredths
    };
    Some(Decimal::from_i128_with_scale(signed, 2))
}

