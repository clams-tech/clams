#![doc = "Parsing of RFC 3339 UTC timestamps."]
use crate::{Timestamp, TimestampError};
use chrono::DateTime;

#[doc = r" Why strict RFC 3339 timestamp text was rejected."]
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub(crate) enum TimestampTextError {
    #[doc = r" The fraction has more than nine digits and cannot be represented exactly."]
    #[error("timestamp fraction exceeds nanosecond precision")]
    FractionTooPrecise,
    #[doc = r" The text is not RFC 3339."]
    #[error("timestamp is not RFC 3339")]
    Syntax(#[from] chrono::ParseError),
    #[doc = r" The instant is outside the supported timestamp range."]
    #[error("timestamp is outside the supported range")]
    Range(#[from] TimestampError),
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
