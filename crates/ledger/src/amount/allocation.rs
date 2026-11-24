#![doc = r" Exact fixed-unit proportional allocation without a wide intermediate product."]

use rust_decimal::Decimal;

use super::{Amount, AmountError, MAX_PRECISION, from_fixed_mantissa};

impl Amount {
    #[doc = r" Splits this amount into `floor(self * taken / total)` and its remainder."]
    #[doc = r""]
    #[doc = r" Flooring is at this amount's declared precision; both returned amounts"]
    #[doc = r" retain that precision and sum exactly to `self`. The ratio amounts must"]
    #[doc = r" share a precision, which may differ from this amount's precision."]
    #[doc = r" No decimal multiplication or division rounding occurs, even when the"]
    #[doc = r" mathematical intermediate product exceeds the amount representation."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`AmountError::PrecisionMismatch`] for differing ratio precisions,"]
    #[doc = r" [`AmountError::ZeroProportionTotal`] for a zero total, or"]
    #[doc = r" [`AmountError::ProportionExceedsTotal`] when `taken` exceeds `total`."]
    pub fn split_proportional_floor(
        self,
        taken: Self,
        total: Self,
    ) -> Result<(Self, Self), AmountError> {
        taken.require_same_precision(total)?;
        let numerator = taken.value.mantissa();
        let denominator = total.value.mantissa();
        if denominator == 0 {
            return Err(AmountError::ZeroProportionTotal);
        }
        if numerator > denominator {
            return Err(AmountError::ProportionExceedsTotal);
        }
        let whole = self.value.mantissa();
        let overflow = AmountError::Overflow {
            precision: self.precision,
        };
        let allocated =
            multiply_divide_floor(whole, numerator, denominator).ok_or(overflow.clone())?;
        let remainder = whole.checked_sub(allocated).ok_or(overflow)?;
        Ok((
            from_fixed_mantissa(allocated, self.precision)?,
            from_fixed_mantissa(remainder, self.precision)?,
        ))
    }

    #[doc = r" Computes `floor(self * factor / 10^shift_down)` at `precision`, without intermediate rounding."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`AmountError::UnsupportedPrecision`], [`AmountError::Negative`] or [`AmountError::Overflow`]."]
    pub fn scale_by_decimal_floor(
        self,
        factor: Decimal,
        shift_down: u32,
        precision: u8,
    ) -> Result<Self, AmountError> {
        if precision > MAX_PRECISION {
            return Err(AmountError::UnsupportedPrecision {
                precision,
                max_precision: MAX_PRECISION,
            });
        }
        if factor.is_sign_negative() && !factor.is_zero() {
            return Err(AmountError::Negative);
        }
        let amount = self.value.mantissa();
        let multiplier = factor.mantissa();
        if amount == 0 || multiplier == 0 {
            return Self::zero(precision);
        }
        let overflow = || AmountError::Overflow { precision };
        let denom_exp = u32::from(self.precision)
            .checked_add(shift_down)
            .and_then(|exp| exp.checked_add(factor.scale()))
            .ok_or_else(overflow)?;
        let target_exp = u32::from(precision);
        let scaled = if target_exp >= denom_exp {
            let ten_pow = 10_i128
                .checked_pow(target_exp.saturating_sub(denom_exp))
                .ok_or_else(overflow)?;
            amount
                .checked_mul(multiplier)
                .and_then(|product| product.checked_mul(ten_pow))
                .ok_or_else(overflow)?
        } else {
            let total_shift = denom_exp.saturating_sub(target_exp);
            let first = total_shift.min(37);
            let rest = total_shift.saturating_sub(first);
            let first_divisor = 10_i128.checked_pow(first).ok_or_else(overflow)?;
            let partial =
                multiply_divide_floor(amount, multiplier, first_divisor).ok_or_else(overflow)?;
            let rest_divisor = 10_i128.checked_pow(rest).ok_or_else(overflow)?;
            partial.checked_div(rest_divisor).ok_or_else(overflow)?
        };
        from_fixed_mantissa(scaled, precision)
    }
}

fn multiply_divide_floor(amount: i128, numerator: i128, denominator: i128) -> Option<i128> {
    if let Some(product) = amount.checked_mul(numerator) {
        return product.checked_div(denominator);
    }
    let mut quotient: i128 = 0;
    let mut remainder: i128 = 0;
    for bit in (0..96_u32).rev() {
        let amount_bit = amount.checked_shr(bit)? & 1;
        let next = remainder
            .checked_mul(2)?
            .checked_add(amount_bit.checked_mul(numerator)?)?;
        quotient = quotient
            .checked_mul(2)?
            .checked_add(next.checked_div(denominator)?)?;
        remainder = next.checked_rem(denominator)?;
    }
    Some(quotient)
}

