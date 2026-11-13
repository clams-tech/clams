#![doc = r" Exact scalar parsing for LND's native protobuf JSON representation."]

use super::super::{
    Amount, DatasetKind, ExactAmount, Map, NormalizeError, SourceProtocol, Timestamp, Value,
    invalid, invalid_caused,
};
use crate::Cause;

pub(in crate::normalize) fn native_u64(
    object: &Map<String, Value>,
    field: &'static str,
) -> Result<u64, NormalizeError> {
    native_decimal(object, field, u64::MAX)
}

pub(in crate::normalize) fn native_msat(
    object: &Map<String, Value>,
    field: &'static str,
) -> Result<ExactAmount, NormalizeError> {
    optional_native_msat(object, field)?
        .ok_or_else(|| invalid_record(&format!("missing millisatoshi amount {field}")))
}

pub(super) fn optional_native_msat(
    object: &Map<String, Value>,
    field: &'static str,
) -> Result<Option<ExactAmount>, NormalizeError> {
    if !object.contains_key(field) {
        return Ok(None);
    }
    native_decimal(object, field, i64::MAX.unsigned_abs())
        .map(Amount::from_msats)
        .map(ExactAmount::new)
        .map(Some)
}

fn native_decimal(
    object: &Map<String, Value>,
    field: &'static str,
    maximum: u64,
) -> Result<u64, NormalizeError> {
    let text = object
        .get(field)
        .and_then(Value::as_str)
        .ok_or_else(|| invalid_record(&format!("missing native integer {field}")))?;
    let value = crate::native_json::parse_canonical_u64(text)
        .ok_or_else(|| invalid_record(&format!("invalid native integer {field}")))?;
    if value > maximum {
        return Err(invalid_record(&format!(
            "native integer {field} exceeds schema"
        )));
    }
    Ok(value)
}

pub(super) fn required_positive_nanos(
    object: &Map<String, Value>,
    field: &'static str,
) -> Result<Timestamp, NormalizeError> {
    optional_nanos(object, field)?
        .ok_or_else(|| invalid_record(&format!("{field} must be positive")))
}

pub(in crate::normalize) fn optional_nanos(
    object: &Map<String, Value>,
    field: &'static str,
) -> Result<Option<Timestamp>, NormalizeError> {
    if !object.contains_key(field) {
        return Ok(None);
    }
    let value = native_decimal(object, field, i64::MAX.unsigned_abs())?;
    if value == 0 {
        return Ok(None);
    }
    let seconds = i64::try_from(value / 1_000_000_000).map_err(|error| {
        invalid_record_caused("native nanoseconds exceed timestamp", Cause::from(error))
    })?;
    let nanos = u32::try_from(value % 1_000_000_000)
        .map_err(|error| invalid_record_caused("invalid native nanoseconds", Cause::from(error)))?;
    Timestamp::new(seconds, nanos).map(Some).map_err(Into::into)
}

pub(in crate::normalize) fn invalid_record(detail: &str) -> NormalizeError {
    invalid(SourceProtocol::Lnd, DatasetKind::Payments, detail)
}

pub(in crate::normalize) fn invalid_record_caused(detail: &str, cause: Cause) -> NormalizeError {
    invalid_caused(SourceProtocol::Lnd, DatasetKind::Payments, detail, cause)
}
