#![doc = r" Fiat code and BTC currency pair types."]
use std::{fmt, str::FromStr};

use crate::error::ModelError;

#[doc = "Default fiat currencies served by the Clams rates server against BTC, in serving order."]
pub const SUPPORTED_FIAT_CODES: [&str; 19] = [
    "USD", "EUR", "JPY", "GBP", "CNY", "AUD", "CAD", "CHF", "HKD", "NZD", "SEK", "KRW", "SGD",
    "MXN", "INR", "BRL", "NOK", "ZAR", "DKK",
];

#[doc = "A validated 3-uppercase-ASCII non-`BTC` fiat currency code."]
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FiatCode(String);

impl FiatCode {
    #[doc = "Validate a fiat currency code."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects any value that is not three uppercase ASCII letters or is `BTC`."]
    pub fn parse(value: &str) -> Result<Self, ModelError> {
        if value.len() != 3
            || !value.bytes().all(|byte| byte.is_ascii_uppercase())
            || value == "BTC"
        {
            return Err(ModelError::UnsupportedFiatCode);
        }
        Ok(Self(value.to_owned()))
    }

    #[doc = "The code as uppercase text."]
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for FiatCode {
    type Err = ModelError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::parse(value)
    }
}

impl fmt::Display for FiatCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[doc = "A Bitcoin-to-fiat pair, written `BTC-USD`. The base is always BTC."]
#[doc = ""]
#[doc = "```"]
#[doc = "use clams_rates::CurrencyPair;"]
#[doc = ""]
#[doc = "let pair: CurrencyPair = \"BTC-EUR\".parse()?;"]
#[doc = "assert_eq!(pair.quote().as_str(), \"EUR\");"]
#[doc = "assert!(\"BTC-btc\".parse::<CurrencyPair>().is_err());"]
#[doc = "# Ok::<(), clams_rates::ModelError>(())"]
#[doc = "```"]
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CurrencyPair {
    quote: FiatCode,
}

impl CurrencyPair {
    #[doc = "The pair of BTC against `quote`."]
    #[must_use]
    pub const fn btc_to(quote: FiatCode) -> Self {
        Self { quote }
    }

    #[doc = "The fiat side of the pair."]
    #[must_use]
    pub const fn quote(&self) -> &FiatCode {
        &self.quote
    }
}

impl FromStr for CurrencyPair {
    type Err = ModelError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let quote = value
            .strip_prefix("BTC-")
            .ok_or(ModelError::InvalidPair)
            .and_then(FiatCode::parse)?;
        Ok(Self { quote })
    }
}

impl fmt::Display for CurrencyPair {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "BTC-{}", self.quote.as_str())
    }
}
