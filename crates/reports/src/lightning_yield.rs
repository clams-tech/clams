#![doc = r" Exact node yield composed from retained operating profit and capital reports."]

use crate::ReportStatus;
use crate::lightning_profitability::{OperatingResult, ProfitError, ProfitProjector, ProfitReport};
use crate::time_weighted::{BalanceError, TimeWeightedProjector, TimeWeightedReport};
use clams_ledger::{Decimal, ExactRatio, RatioError};
use thiserror::Error;

#[doc = r" Explicit positive annualization duration, bounded by `u64` nanoseconds."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Annualization {
    nanoseconds: u64,
}
impl Annualization {
    #[doc = r" Explicit conventional 365.25-day year; never chosen implicitly."]
    #[must_use]
    pub const fn year_365_25_days() -> Self {
        Self {
            nanoseconds: 31_557_600_000_000_000,
        }
    }
}

#[doc = r" Exact signed ratio; zero is normalized to `Nonnegative`."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignedYield {
    #[doc = r" Zero or positive return."]
    Nonnegative(ExactRatio),
    #[doc = r" Strictly negative return magnitude."]
    Negative(ExactRatio),
}
impl SignedYield {
    #[doc = r" Nonnegative magnitude; callers retain the sign when presenting it."]
    #[must_use]
    pub const fn magnitude(self) -> ExactRatio {
        match self {
            Self::Nonnegative(value) | Self::Negative(value) => value,
        }
    }
    #[doc = r" Exact percentage without intermediate rounding."]
    #[doc = r" # Errors"]
    #[doc = r" Rejects an exact result outside the bounded ratio representation."]
    pub fn percentage(self) -> Result<Self, RatioError> {
        let magnitude = self.magnitude().checked_mul(ExactRatio::new(100, 1)?)?;
        Ok(match self {
            Self::Negative(_) if magnitude.numerator() != 0 => Self::Negative(magnitude),
            Self::Nonnegative(_) | Self::Negative(_) => Self::Nonnegative(magnitude),
        })
    }
}

#[doc = r" Why no defensible annualized return can be reported."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum YieldUnavailable {
    #[doc = r" Operating history or cost attribution is incomplete or unknown."]
    ProfitIncomplete,
    #[doc = r" Supporting capital history or opening authority is incomplete or unknown."]
    CapitalIncomplete,
    #[doc = r" The requested interval is empty."]
    ZeroDuration,
    #[doc = r" Complete history establishes zero deployed capital exposure."]
    ZeroCapital,
}
#[doc = r" Exact return availability; both supporting reports remain inspectable."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum YieldOutcome {
    #[doc = r" Annualized signed return on time-weighted capital."]
    Available(SignedYield),
    #[doc = r" Missing authority or an undefined ratio."]
    Unavailable(YieldUnavailable),
}
#[doc = r" Invalid composition, distinct from a valid but unavailable result."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum YieldError {
    #[doc = r" Exact ratio arithmetic exceeded its representation."]
    #[error(transparent)]
    Ratio(#[from] RatioError),
    #[doc = "Operating totals could not be represented."]
    #[error(transparent)]
    Profit(#[from] ProfitError),
    #[doc = "Capital could not be calculated."]
    #[error(transparent)]
    Balance(#[from] BalanceError),
}
#[doc = r" Operating profit, capital exposure and their annualized return."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeYieldReport {
    profit: ProfitReport,
    capital: TimeWeightedReport,
    outcome: YieldOutcome,
}
impl NodeYieldReport {
    #[doc = "Finishes operating profit and native capital and calculates their annualized return."]
    #[doc = "# Errors"]
    #[doc = "Returns operating, capital or exact ratio arithmetic failures."]
    pub fn try_new(
        profit: ProfitProjector,
        capital: TimeWeightedProjector,
        annualization: Annualization,
    ) -> Result<Self, YieldError> {
        let profit = profit.finish()?;
        let capital = capital.finish()?;
        let outcome = calculate(&profit, &capital, annualization)?;
        Ok(Self {
            profit,
            capital,
            outcome,
        })
    }
    #[doc = r" Original numerator projection, including excluded costs and coverage."]
    #[must_use]
    pub const fn profit(&self) -> &ProfitReport {
        &self.profit
    }
    #[doc = r" Original denominator projection, including opening and supporting history."]
    #[must_use]
    pub const fn capital(&self) -> &TimeWeightedReport {
        &self.capital
    }
    #[doc = "Combined profit and capital coverage; missing authority stays explicit."]
    #[must_use]
    pub fn status(&self) -> ReportStatus {
        match (self.profit.status(), self.capital.status()) {
            (ReportStatus::Complete, ReportStatus::Complete) => ReportStatus::Complete,
            (ReportStatus::Unknown, ReportStatus::Unknown) => ReportStatus::Unknown,
            _ => ReportStatus::Incomplete,
        }
    }
    #[doc = r" Exact signed return or its unavailability reason."]
    #[must_use]
    pub const fn outcome(&self) -> YieldOutcome {
        self.outcome
    }
}
fn calculate(
    profit: &ProfitReport,
    capital: &TimeWeightedReport,
    annualization: Annualization,
) -> Result<YieldOutcome, YieldError> {
    let unavailable = |reason| Ok(YieldOutcome::Unavailable(reason));
    if profit.period().start == profit.period().end {
        return unavailable(YieldUnavailable::ZeroDuration);
    }
    if profit.status() != ReportStatus::Complete {
        return unavailable(YieldUnavailable::ProfitIncomplete);
    }
    let net = profit.known_subtotal();
    if capital.status() != ReportStatus::Complete {
        return unavailable(YieldUnavailable::CapitalIncomplete);
    }
    let Some(exposure) = capital.exposure_minor_ns() else {
        return unavailable(YieldUnavailable::CapitalIncomplete);
    };
    if exposure == 0 {
        return unavailable(YieldUnavailable::ZeroCapital);
    }
    let (amount, negative) = match net {
        OperatingResult::Surplus(amount) => (amount, false),
        OperatingResult::Deficit(amount) => (amount, true),
    };
    let magnitude = ExactRatio::new(amount.value().mantissa().unsigned_abs(), exposure)?
        .checked_mul(ExactRatio::new(u128::from(annualization.nanoseconds), 1)?)?;
    Ok(YieldOutcome::Available(
        if negative && magnitude.numerator() != 0 {
            SignedYield::Negative(magnitude)
        } else {
            SignedYield::Nonnegative(magnitude)
        },
    ))
}

#[doc = r" Rounds an exact ratio to `precision` decimal places using banker's (half-to-even) rounding."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns [`RatioError::Overflow`] if scaling or decimal conversion overflows."]
pub fn rounded(value: ExactRatio, precision: u8) -> Result<Decimal, RatioError> {
    let scale = 10_u128
        .checked_pow(u32::from(precision))
        .ok_or(RatioError::Overflow)?;
    let scaled = value.checked_mul(ExactRatio::new(scale, 1)?)?;
    let integer = scaled
        .numerator()
        .checked_div(scaled.denominator())
        .ok_or(RatioError::Overflow)?;
    let remainder = scaled
        .numerator()
        .checked_rem(scaled.denominator())
        .ok_or(RatioError::Overflow)?;
    let complement = scaled
        .denominator()
        .checked_sub(remainder)
        .ok_or(RatioError::Overflow)?;
    let round_up = remainder > complement || (remainder == complement && integer % 2 != 0);
    let rounded = integer
        .checked_add(u128::from(round_up))
        .ok_or(RatioError::Overflow)?;
    let Ok(mantissa) = i128::try_from(rounded) else {
        return Err(RatioError::Overflow);
    };
    let Ok(decimal) = Decimal::try_from_i128_with_scale(mantissa, u32::from(precision)) else {
        return Err(RatioError::Overflow);
    };
    Ok(decimal)
}

#[doc = r" Converts a signed yield ratio to a normalized decimal rounded to 8 decimal places with half-to-even rounding."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns [`RatioError::Overflow`] if scaling or decimal conversion overflows."]
pub fn signed_ratio_decimal(value: SignedYield) -> Result<Decimal, RatioError> {
    let mut rounded = rounded(value.magnitude(), 8)?;
    if matches!(value, SignedYield::Negative(_)) && !rounded.is_zero() {
        rounded.set_sign_negative(true);
    }
    Ok(rounded.normalize())
}
