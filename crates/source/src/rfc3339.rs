#![doc = "Parsing of RFC 3339, fixed UTC and declared-format timestamp text."]
use crate::{Timestamp, TimestampError};
use chrono::{DateTime, NaiveDateTime};

#[doc = r" Why strict RFC 3339 timestamp text was rejected."]
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub(crate) enum TimestampTextError {
    #[doc = r" The fraction has more than nine digits and cannot be represented exactly."]
    #[error("timestamp fraction exceeds nanosecond precision")]
    FractionTooPrecise,
    #[doc = r" The text does not match the selected timestamp format."]
    #[error("timestamp does not match its declared format")]
    Syntax(#[from] chrono::ParseError),
    #[doc = "The date and time do not use a fixed UTC YYYY-MM-DD HH:MM:SS format."]
    #[error("timestamp is not a fixed UTC date and time")]
    UtcFormat,
    #[doc = r" The instant is outside the supported timestamp range."]
    #[error("timestamp is outside the supported range")]
    Range(#[from] TimestampError),
}

impl From<TimestampTextError> for crate::Cause {
    fn from(error: TimestampTextError) -> Self {
        match error {
            TimestampTextError::FractionTooPrecise | TimestampTextError::Range(_) => {
                Self::Timestamp
            }
            TimestampTextError::UtcFormat | TimestampTextError::Syntax(_) => Self::Rejected,
        }
    }
}

#[doc = r" Parses an RFC 3339 instant to UTC, rejecting fractions finer than nanoseconds."]
pub(crate) fn parse_utc(value: &str) -> Result<Timestamp, TimestampTextError> {
    if value
        .split_once('.')
        .is_some_and(|(_, suffix)| suffix.bytes().take_while(u8::is_ascii_digit).count() > 9)
    {
        return Err(TimestampTextError::FractionTooPrecise);
    }
    let parsed = DateTime::parse_from_rfc3339(value)?.to_utc();
    Ok(Timestamp::new(
        parsed.timestamp(),
        parsed.timestamp_subsec_nanos(),
    )?)
}

#[doc = "Parses a fixed UTC date and time with at most nine fractional digits."]
pub(crate) fn parse_naive(value: &str) -> Result<NaiveDateTime, TimestampTextError> {
    let (base, fraction) = value
        .split_once('.')
        .map_or((value, None), |(base, fraction)| (base, Some(fraction)));
    if base.len() != 19
        || fraction.is_some_and(|fraction| {
            fraction.is_empty()
                || fraction.len() > 9
                || !fraction.bytes().all(|byte| byte.is_ascii_digit())
        })
    {
        return Err(TimestampTextError::UtcFormat);
    }
    Ok(NaiveDateTime::parse_from_str(
        value,
        "%Y-%m-%d %H:%M:%S%.f",
    )?)
}

#[doc = "Parses English month, date and twelve-hour time text without inferring an offset."]
pub(crate) fn parse_english_datetime(value: &str) -> Result<NaiveDateTime, chrono::ParseError> {
    parse_formatted(value, "%B %e, %Y %I:%M:%S %p")
}

#[doc = "Parses date and time text in a declared strftime format without inferring an offset."]
pub(crate) fn parse_formatted(
    value: &str,
    format: &str,
) -> Result<NaiveDateTime, chrono::ParseError> {
    NaiveDateTime::parse_from_str(value, format)
}
