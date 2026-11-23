#![doc = "Exact source-text conversions supported in declarative CSV columns."]

use super::DecimalFormat;
use crate::custom::CustomMappingError;
use crate::{Cause, native_json, rfc3339};
use chrono::{DateTime, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};

#[doc = "An explicit conversion from source cell text to canonical decimal or timestamp text."]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CsvTransform {
    #[doc = "Use the selected text unchanged."]
    #[default]
    Identity,
    #[doc = "Convert a decimal spelled in the declared format to canonical decimal text."]
    Decimal(DecimalFormat),
    #[doc = "Convert a UTC date and time in YYYY-MM-DD HH:MM:SS with optional fractional seconds."]
    UtcDateTime,
    #[doc = "Convert an English date such as May 6, 2025 05:35:40 PM, interpreted as UTC."]
    #[serde(rename = "english_month_12_hour")]
    EnglishMonth12Hour,
    #[doc = "Convert exact signed Unix seconds to RFC3339 UTC."]
    UnixSeconds,
    #[doc = "Convert exact signed Unix milliseconds to RFC3339 UTC."]
    UnixMilliseconds,
}

impl CsvTransform {
    pub(super) fn validate(&self) -> Result<(), CustomMappingError> {
        match self {
            Self::Decimal(format) => format.validate(),
            Self::Identity
            | Self::UtcDateTime
            | Self::EnglishMonth12Hour
            | Self::UnixSeconds
            | Self::UnixMilliseconds => Ok(()),
        }
    }

    pub(super) fn apply(&self, input: &str) -> Result<String, Cause> {
        match self {
            Self::Identity => Ok(input.to_owned()),
            Self::Decimal(format) => format.canonical(input).ok_or(Cause::Amount),
            Self::UtcDateTime => Ok(canonical_timestamp(
                rfc3339::parse_naive(input).map_err(Cause::from)?.and_utc(),
            )),
            Self::EnglishMonth12Hour => {
                let date = rfc3339::parse_english_datetime(input)
                    .map_err(|error| Cause::from(rfc3339::TimestampTextError::from(error)))?;
                Ok(canonical_timestamp(date.and_utc()))
            }
            Self::UnixSeconds => {
                let seconds = native_json::parse_ascii_i64(input).ok_or(Cause::IntegerSyntax)?;
                DateTime::from_timestamp(seconds, 0)
                    .map(canonical_timestamp)
                    .ok_or(Cause::Timestamp)
            }
            Self::UnixMilliseconds => {
                let milliseconds =
                    native_json::parse_ascii_i64(input).ok_or(Cause::IntegerSyntax)?;
                DateTime::from_timestamp_millis(milliseconds)
                    .map(canonical_timestamp)
                    .ok_or(Cause::Timestamp)
            }
        }
    }
}

fn canonical_timestamp(date: DateTime<Utc>) -> String {
    date.to_rfc3339_opts(SecondsFormat::AutoSi, true)
}
