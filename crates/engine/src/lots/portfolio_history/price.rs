#![doc = "Adapts classified cached rates to exact report quotes without rounding or reclassification."]

use clams_ledger::Amount;
use clams_rates::{CurrencyPair, Rate};
use clams_reports::portfolio_history::PortfolioPrice;

use super::super::{LotsError, rate_price, rate_reference};
use crate::{ProjectionError, rates::RateLookup};

pub(super) fn input(pair: &CurrencyPair, rate: RateLookup) -> Result<PortfolioPrice, LotsError> {
    Ok(match rate {
        RateLookup::Found(rate) => PortfolioPrice::Found {
            per_btc: quote(&rate)?,
            evidence: rate_reference(pair, &rate)?,
        },
        RateLookup::Stale { rate, age_hours } => PortfolioPrice::Stale {
            per_btc: quote(&rate)?,
            evidence: rate_reference(pair, &rate)?,
            age_hours,
        },
        RateLookup::Missing => PortfolioPrice::Missing,
    })
}

fn quote(rate: &Rate) -> Result<Amount, LotsError> {
    let price = rate_price(rate)?;
    let precision = u8::try_from(price.scale()).map_err(ProjectionError::invalid_because(
        "market rate precision exceeds u8",
    ))?;
    Ok(Amount::new(price, precision)?)
}
