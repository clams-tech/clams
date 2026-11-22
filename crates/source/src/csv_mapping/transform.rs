#![doc = "Exact source-text conversions supported in declarative CSV columns."]

use crate::{Cause, native_json, rfc3339};
use chrono::{DateTime, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};

#[doc = "An explicit conversion from source cell text to canonical decimal or timestamp text."]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CsvTransform {
    #[doc = "Use the selected text unchanged."]
    #[default]
    Identity,
    #[doc = "Remove valid comma thousands groups from an exact decimal."]
    GroupedDecimal,
    #[doc = "Require a dollar sign and remove valid comma thousands groups."]
    UsdGroupedDecimal,
    #[doc = "Require a bitcoin sign and remove valid comma thousands groups."]
    BtcGroupedDecimal,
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
    pub(super) fn apply(self, input: &str) -> Result<String, Cause> {
        match self {
            Self::Identity => Ok(input.to_owned()),
            Self::GroupedDecimal => grouped_decimal(input, "").ok_or(Cause::Amount),
            Self::UsdGroupedDecimal => grouped_decimal(input, "$").ok_or(Cause::Amount),
            Self::BtcGroupedDecimal => grouped_decimal(input, "₿").ok_or(Cause::Amount),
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

pub(crate) fn grouped_decimal(input: &str, prefix: &str) -> Option<String> {
    let (sign, unsigned) = input
        .strip_prefix('-')
        .map_or(("", input), |rest| ("-", rest));
    let value = unsigned.strip_prefix(prefix)?;
    let (whole, fraction) = value
        .split_once('.')
        .map_or((value, ""), |(whole, tail)| (whole, tail));
    if !digits_or_empty(fraction) || value.ends_with('.') || !valid_groups(whole) {
        return None;
    }
    let output = value.replace(',', "");
    Some(format!("{sign}{output}"))
}

fn valid_groups(whole: &str) -> bool {
    let mut groups = whole.split(',');
    let Some(first) = groups.next() else {
        return false;
    };
    let Some(second) = groups.next() else {
        return digits(first);
    };
    !first.is_empty()
        && first.len() <= 3
        && digits(first)
        && std::iter::once(second)
            .chain(groups)
            .all(|group| group.len() == 3 && digits(group))
}

fn digits(input: &str) -> bool {
    !input.is_empty() && digits_or_empty(input)
}

fn digits_or_empty(input: &str) -> bool {
    input.bytes().all(|byte| byte.is_ascii_digit())
}
