#![doc = r" Fiat code and BTC currency pair types."]
use std::{fmt, str::FromStr};

use crate::error::ModelError;

#[doc = "A three-letter uppercase ASCII fiat currency code other than `BTC`."]
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FiatCode(String);

impl FiatCode {
    #[doc = "Validate a fiat code."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects anything but three uppercase ASCII letters, and `BTC`."]
    pub fn parse(value: &str) -> Result<Self, ModelError> {
        if !clams_ledger::is_fiat_currency_code(value) {
            return Err(ModelError::InvalidFiatCode);
        }
        Ok(Self(value.to_owned()))
    }

    #[doc = "The code as uppercase text."]
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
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
