#![doc = r" Rate value with its price, granularity and source."]
use std::str::FromStr;

use rust_decimal::Decimal;

use crate::{error::ModelError, time::UtcHour};

const MAX_PRICE_TEXT_BYTES: usize = 40;
const MAX_PRICE_SCALE: u32 = 12;

#[doc = "How long a rate stays representative after its timestamp."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Granularity {
    #[doc = "Representative for one hour."]
    Hour,
    #[doc = "Representative for 24 hours."]
    Day,
}

impl Granularity {
    #[doc = "Hours a rate of this granularity remains representative."]
    #[must_use]
    pub const fn span_hours(self) -> i64 {
        match self {
            Self::Hour => 1,
            Self::Day => 24,
        }
    }

    #[doc = "Stable lowercase name used by the archive format."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Hour => "hour",
            Self::Day => "day",
        }
    }

    #[doc = "Parse the archive-format name."]
    #[doc = ""]
    #[doc = "Returns `None` for any other text."]
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "hour" => Some(Self::Hour),
            "day" => Some(Self::Day),
            _ => None,
        }
    }
}

#[doc = "Validated wire provenance identifier for an exchange rate."]
pub type Source = clams_ledger::RateSource;

#[doc = "An exact fiat price of one BTC. The pair is held by the enclosing batch."]
#[doc = ""]
#[doc = "A rate labelled with hour `H` is the close of the hourly candle that ends at `H`, so it was"]
#[doc = "fully observed at `H` and never looks ahead."]
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rate {
    at: UtcHour,
    price: Decimal,
    granularity: Granularity,
    source: Source,
}

impl Rate {
    #[doc = "Build a rate."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects a zero, negative, or over-precise price (more than 12 fractional digits)."]
    pub fn new(
        at: UtcHour,
        price: Decimal,
        granularity: Granularity,
        source: Source,
    ) -> Result<Self, ModelError> {
        check_price(price)?;
        Ok(Self {
            at,
            price,
            granularity,
            source,
        })
    }

    #[doc = "The hour at whose end the price was observed."]
    #[must_use]
    pub const fn at(&self) -> UtcHour {
        self.at
    }

    #[doc = "Exact fiat price of one BTC."]
    #[must_use]
    pub const fn price(&self) -> Decimal {
        self.price
    }

    #[doc = "Window over which the rate is representative."]
    #[must_use]
    pub const fn granularity(&self) -> Granularity {
        self.granularity
    }

    #[doc = "Fetch source."]
    #[must_use]
    pub const fn source(&self) -> &Source {
        &self.source
    }
}

#[doc = "Parse a plain decimal such as `12345.67`: ASCII digits with at most one interior point."]
#[doc = ""]
#[doc = "Signs, exponents, separators, and whitespace are rejected."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Returns [`ModelError::InvalidPrice`] for malformed, zero, or over-precise text."]
pub fn parse_price(text: &str) -> Result<Decimal, ModelError> {
    let digits_and_point = text
        .bytes()
        .all(|byte| byte.is_ascii_digit() || byte == b'.');
    let points = text.bytes().filter(|byte| *byte == b'.').count();
    let edge_point = text.starts_with('.') || text.ends_with('.');
    if text.is_empty()
        || text.len() > MAX_PRICE_TEXT_BYTES
        || !digits_and_point
        || points > 1
        || edge_point
    {
        return Err(ModelError::InvalidPrice);
    }
    let price = Decimal::from_str(text).map_err(ModelError::UnrepresentablePrice)?;
    check_price(price)?;
    Ok(price)
}

fn check_price(price: Decimal) -> Result<(), ModelError> {
    if price <= Decimal::ZERO || price.scale() > MAX_PRICE_SCALE {
        return Err(ModelError::InvalidPrice);
    }
    Ok(())
}
