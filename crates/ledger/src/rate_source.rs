#![doc = "Validated wire provenance identifiers for exchange rates."]

use std::{borrow::Cow, fmt, str::FromStr};

use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error as DeError};
use thiserror::Error;

#[doc = "Maximum UTF-8 bytes in a validated exchange-rate source identifier."]
pub const MAX_RATE_SOURCE_BYTES: usize = 64;

#[doc = "Rejection returned when an exchange-rate source identifier is empty, oversized, or malformed."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
#[error("exchange rate source identifier is malformed")]
pub struct RateSourceError;

#[doc = "Validated wire provenance identifier for an exchange rate."]
#[doc = ""]
#[doc = "Well-known values are provided as constants ([`Self::BITSTAMP`], [`Self::COINCODEX`],"]
#[doc = "[`Self::BITSTAMP_FRED`], [`Self::COINCODEX_FRED`]), while [`Self::parse`] accepts any valid"]
#[doc = "forward-compatible lowercase wire source identifier."]
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RateSource(Cow<'static, str>);

impl RateSource {
    #[doc = "A Bitstamp hourly close in the pair's own market."]
    pub const BITSTAMP: Self = Self(Cow::Borrowed("bitstamp"));
    #[doc = "A `CoinCodex` daily `BTC-USD` close from before Bitstamp history begins."]
    pub const COINCODEX: Self = Self(Cow::Borrowed("coincodex"));
    #[doc = "A Bitstamp `BTC-USD` close crossed with a daily FRED rate."]
    pub const BITSTAMP_FRED: Self = Self(Cow::Borrowed("bitstamp+fred"));
    #[doc = "A `CoinCodex` `BTC-USD` close crossed with a daily FRED rate."]
    pub const COINCODEX_FRED: Self = Self(Cow::Borrowed("coincodex+fred"));

    #[doc = "Returns the canonical lowercase wire identifier."]
    #[must_use]
    pub fn as_str(&self) -> &str {
        self.0.as_ref()
    }

    #[doc = "Validates and parses a wire-format exchange-rate source identifier."]
    #[doc = ""]
    #[doc = "Accepts lowercase ASCII alphanumeric identifiers up to [`MAX_RATE_SOURCE_BYTES`] bytes"]
    #[doc = "with interior non-consecutive `+`, `-`, `_`, or `.` separators."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns [`RateSourceError`] for empty, oversized, or malformed identifiers."]
    pub fn parse(value: &str) -> Result<Self, RateSourceError> {
        match value {
            "bitstamp" => Ok(Self::BITSTAMP),
            "coincodex" => Ok(Self::COINCODEX),
            "bitstamp+fred" => Ok(Self::BITSTAMP_FRED),
            "coincodex+fred" => Ok(Self::COINCODEX_FRED),
            _ => {
                if !is_valid_rate_source(value) {
                    return Err(RateSourceError);
                }
                Ok(Self(Cow::Owned(value.to_owned())))
            }
        }
    }

    #[doc = "Returns the same BTC leg crossed with a FRED daily rate."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns [`RateSourceError`] if appending `+fred` would exceed [`MAX_RATE_SOURCE_BYTES`]."]
    pub fn crossed(&self) -> Result<Self, RateSourceError> {
        match self.as_str() {
            "bitstamp" | "bitstamp+fred" => Ok(Self::BITSTAMP_FRED),
            "coincodex" | "coincodex+fred" => Ok(Self::COINCODEX_FRED),
            other if other.ends_with("+fred") => Ok(self.clone()),
            other => Self::parse(&format!("{other}+fred")),
        }
    }
}

const fn is_edge_byte(byte: u8) -> bool {
    byte.is_ascii_lowercase() || byte.is_ascii_digit()
}

fn is_valid_rate_source(value: &str) -> bool {
    let bytes = value.as_bytes();
    let Some((first, last)) = bytes.first().zip(bytes.last()) else {
        return false;
    };
    if bytes.len() > MAX_RATE_SOURCE_BYTES || !is_edge_byte(*first) || !is_edge_byte(*last) {
        return false;
    }
    let mut previous_separator = false;
    for &byte in bytes {
        if is_edge_byte(byte) {
            previous_separator = false;
        } else if matches!(byte, b'+' | b'-' | b'_' | b'.') && !previous_separator {
            previous_separator = true;
        } else {
            return false;
        }
    }
    true
}

impl FromStr for RateSource {
    type Err = RateSourceError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::parse(value)
    }
}

impl fmt::Display for RateSource {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for RateSource {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for RateSource {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        Self::parse(&value).map_err(D::Error::custom)
    }
}

