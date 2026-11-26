#![doc = "Exact source-text conversions supported in declarative CSV columns."]

use super::DecimalFormat;
use crate::custom::{CustomMappingError, MAX_CUSTOM_FIELD_BYTES};
use crate::{Cause, native_json, rfc3339};
use chrono::format::{Fixed, Item, Numeric, StrftimeItems};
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
    #[doc = "Convert a date and time in the declared chrono strftime format, such as"]
    #[doc = "`%m/%d/%Y, %I:%M:%S %p`, interpreted as UTC. Numeric fields accept single digits."]
    Format(String),
    #[doc = "Convert exact signed Unix seconds to RFC3339 UTC."]
    UnixSeconds,
    #[doc = "Convert exact signed Unix milliseconds to RFC3339 UTC."]
    UnixMilliseconds,
}

impl CsvTransform {
    #[doc = "Whether this transform outputs RFC 3339 UTC timestamp text."]
    pub(crate) const fn yields_timestamp(&self) -> bool {
        matches!(
            self,
            Self::UtcDateTime | Self::Format(_) | Self::UnixSeconds | Self::UnixMilliseconds
        )
    }

    pub(super) fn validate(&self) -> Result<(), CustomMappingError> {
        match self {
            Self::Decimal(format) => format.validate(),
            Self::Format(format) => validate_format(format),
            Self::Identity | Self::UtcDateTime | Self::UnixSeconds | Self::UnixMilliseconds => {
                Ok(())
            }
        }
    }

    pub(super) fn apply(&self, input: &str) -> Result<String, Cause> {
        match self {
            Self::Identity => Ok(input.to_owned()),
            Self::Decimal(format) => format.canonical(input).ok_or(Cause::Amount),
            Self::UtcDateTime => Ok(canonical_timestamp(
                rfc3339::parse_naive(input).map_err(Cause::from)?.and_utc(),
            )),
            Self::Format(format) => {
                let date = rfc3339::parse_formatted(input, format)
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

fn validate_format(format: &str) -> Result<(), CustomMappingError> {
    if format.is_empty() || format.len() > MAX_CUSTOM_FIELD_BYTES {
        return Err(CustomMappingError::Invalid("timestamp format length"));
    }
    if StrftimeItems::new(format).all(|item| naive_item(&item)) {
        Ok(())
    } else {
        Err(CustomMappingError::Invalid(
            "timestamp format must be valid strftime with no time zone, offset, epoch or variable-width %.f fraction",
        ))
    }
}

#[doc = "Whether a format item reads only local date or time text, exactly."]
fn naive_item(item: &Item<'_>) -> bool {
    match item {
        Item::Literal(_) | Item::OwnedLiteral(_) | Item::Space(_) | Item::OwnedSpace(_) => true,
        Item::Numeric(numeric, _) => !matches!(numeric, Numeric::Timestamp),
        Item::Fixed(Fixed::Internal(_)) => {
            StrftimeItems::new("%3f%6f%9f").any(|exact| exact == *item)
        }
        Item::Fixed(fixed) => matches!(
            fixed,
            Fixed::ShortMonthName
                | Fixed::LongMonthName
                | Fixed::ShortWeekdayName
                | Fixed::LongWeekdayName
                | Fixed::LowerAmPm
                | Fixed::UpperAmPm
                | Fixed::Nanosecond3
                | Fixed::Nanosecond6
                | Fixed::Nanosecond9
        ),
        Item::Error => false,
    }
}
