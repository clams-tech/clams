#![doc = "Arithmetic daily means of observed prices, with sample counts and source provenance."]

use rust_decimal::Decimal;

use crate::{ModelError, Rate, Source, UtcHour};

#[doc = "Mean of the observations supplied for one UTC calendar day; missing hours are never filled."]
#[non_exhaustive]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DailyAverage {
    #[doc = "UTC midnight of the observed day."]
    pub day: UtcHour,
    #[doc = "Arithmetic mean, rounded by exact decimal division to its representable precision."]
    pub price: Decimal,
    #[doc = "Number of observed hourly or daily prices contributing once each."]
    pub samples: u32,
    #[doc = "Distinct stated sources, ordered by their first observation."]
    pub sources: Vec<Source>,
}

#[doc = "Groups strictly ascending observations by UTC day and averages only supplied prices."]
#[doc = "# Errors"]
#[doc = "Rejects duplicate or unordered hours and arithmetic that cannot be represented as a decimal."]
pub fn daily_averages(rates: &[Rate]) -> Result<Vec<DailyAverage>, ModelError> {
    if rates
        .windows(2)
        .any(|pair| matches!(pair, [first, next] if first.at() >= next.at()))
    {
        return Err(ModelError::NotAscending);
    }
    rates
        .chunk_by(|a, b| a.at().hours().div_euclid(24) == b.at().hours().div_euclid(24))
        .map(average)
        .collect()
}

fn average(rates: &[Rate]) -> Result<DailyAverage, ModelError> {
    let first = rates.first().ok_or(ModelError::InvalidWindow)?;
    let day = first
        .at()
        .hours()
        .div_euclid(24)
        .checked_mul(24)
        .ok_or(ModelError::TimestampOutOfRange)?;
    let total = rates.iter().try_fold(Decimal::ZERO, |sum, rate| {
        sum.checked_add(rate.price())
            .ok_or(ModelError::InvalidPrice)
    })?;
    let samples = u32::try_from(rates.len()).map_err(ModelError::SampleCount)?;
    let price = total
        .checked_div(Decimal::from(samples))
        .ok_or(ModelError::InvalidPrice)?;
    let mut sources = Vec::new();
    for rate in rates {
        if !sources.contains(rate.source()) {
            sources.push(rate.source().clone());
        }
    }
    Ok(DailyAverage {
        day: UtcHour::from_hours(day)?,
        price,
        samples,
        sources,
    })
}
