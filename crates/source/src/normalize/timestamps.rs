#![doc = "Timestamp field extraction and parsing for normalization."]
use super::{
    DatasetKind, Map, NormalizeError, SourceProtocol, Timestamp, Value, invalid, invalid_caused,
};
use crate::Cause;

pub(super) fn timestamp_field(
    object: &Map<String, Value>,
    field: &'static str,
    protocol: SourceProtocol,
    dataset: DatasetKind,
) -> Result<Timestamp, NormalizeError> {
    optional_timestamp(object, field, protocol, dataset)?
        .ok_or_else(|| invalid(protocol, dataset, &format!("missing timestamp {field}")))
}

pub(super) fn optional_timestamp(
    object: &Map<String, Value>,
    field: &'static str,
    protocol: SourceProtocol,
    dataset: DatasetKind,
) -> Result<Option<Timestamp>, NormalizeError> {
    let Some(value) = object.get(field) else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(None);
    }
    let text = match value {
        Value::Number(number) => number.to_string(),
        Value::String(text) => text.clone(),
        Value::Null | Value::Bool(_) | Value::Array(_) | Value::Object(_) => {
            return Err(invalid(
                protocol,
                dataset,
                &format!("invalid timestamp {field}"),
            ));
        }
    };
    parse_seconds(&text).map(Some).map_err(|(detail, cause)| {
        invalid_caused(
            protocol,
            dataset,
            &format!("invalid timestamp {field}: {detail}"),
            cause,
        )
    })
}

pub(super) fn parse_seconds(value: &str) -> Result<Timestamp, (&'static str, Cause)> {
    let (whole, fraction) = value.split_once('.').unwrap_or((value, ""));
    let seconds = whole
        .parse::<i64>()
        .map_err(|error| ("seconds", Cause::from(error)))?;
    if fraction.len() > 9 {
        return Err(("fraction", Cause::Rejected));
    }
    let mut nanos = if fraction.is_empty() {
        0
    } else {
        crate::native_json::parse_ascii_u32(fraction).ok_or(("fraction", Cause::Rejected))?
    };
    for _ in fraction.len()..9 {
        nanos = nanos.checked_mul(10).ok_or(("fraction", Cause::Rejected))?;
    }
    Timestamp::new(seconds, nanos).map_err(|error| ("nanoseconds", Cause::from(error)))
}

pub(super) fn timestamp_from_nanos(value: u64) -> Result<Timestamp, NormalizeError> {
    let seconds = i64::try_from(value / 1_000_000_000).map_err(|error| {
        invalid_caused(
            SourceProtocol::Lnd,
            DatasetKind::Forwards,
            "timestamp seconds exceed i64",
            Cause::from(error),
        )
    })?;
    let nanos = u32::try_from(value % 1_000_000_000).unwrap_or(999_999_999);
    Timestamp::new(seconds, nanos).map_err(Into::into)
}
