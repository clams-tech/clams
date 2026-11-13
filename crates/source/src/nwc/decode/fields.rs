#![doc = r" Bounded JSON field accessors shared by NWC response decoders."]

use super::super::{DecodeError, Millisatoshi, UnixSeconds};
use serde_json::{Map, Value};

const MAX_NAME_BYTES: usize = 64;

pub(super) fn non_null<'a>(value: &'a Map<String, Value>, key: &str) -> Option<&'a Value> {
    value.get(key).filter(|value| !value.is_null())
}

pub(super) fn required<'a>(
    value: &'a Map<String, Value>,
    key: &str,
) -> Result<&'a Value, DecodeError> {
    value.get(key).ok_or(DecodeError::InvalidField)
}

pub(super) fn required_text<'a>(
    value: &'a Map<String, Value>,
    key: &str,
    max_bytes: usize,
) -> Result<&'a str, DecodeError> {
    text(required(value, key)?, max_bytes)
}

pub(super) fn required_name<'a>(
    value: &'a Map<String, Value>,
    key: &str,
) -> Result<&'a str, DecodeError> {
    bounded_name(
        required(value, key)?
            .as_str()
            .ok_or(DecodeError::InvalidField)?,
    )
}

pub(super) fn required_u64(value: &Map<String, Value>, key: &str) -> Result<u64, DecodeError> {
    unsigned(required(value, key)?)
}

pub(super) fn optional<T>(
    value: &Map<String, Value>,
    key: &str,
    parse: impl FnOnce(&Value) -> Result<T, DecodeError>,
) -> Result<Option<T>, DecodeError> {
    match value.get(key) {
        None => Ok(None),
        Some(Value::Null) => Err(DecodeError::InvalidField),
        Some(value) => parse(value).map(Some),
    }
}

pub(super) fn optional_nullable<T>(
    value: &Map<String, Value>,
    key: &str,
    parse: impl FnOnce(&Value) -> Result<T, DecodeError>,
) -> Result<Option<T>, DecodeError> {
    match value.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => parse(value).map(Some),
    }
}

pub(super) fn as_object(value: &Value) -> Result<&Map<String, Value>, DecodeError> {
    value.as_object().ok_or(DecodeError::InvalidEnvelope)
}

pub(super) fn as_object_non_null(value: &Value) -> Result<&Map<String, Value>, DecodeError> {
    value.as_object().ok_or(DecodeError::InvalidField)
}

pub(super) fn unsigned(value: &Value) -> Result<u64, DecodeError> {
    value.as_u64().ok_or(DecodeError::InvalidField)
}

pub(super) fn msat(value: &Value) -> Result<Millisatoshi, DecodeError> {
    unsigned(value).map(Millisatoshi::new)
}

pub(super) fn seconds(value: &Value) -> Result<UnixSeconds, DecodeError> {
    unsigned(value).map(UnixSeconds::new)
}

pub(super) fn text(value: &Value, max_bytes: usize) -> Result<&str, DecodeError> {
    let value = value.as_str().ok_or(DecodeError::InvalidField)?;
    if value.len() > max_bytes {
        return Err(DecodeError::InvalidField);
    }
    Ok(value)
}

pub(super) fn nonempty_text(value: &Value, max_bytes: usize) -> Result<&str, DecodeError> {
    let value = text(value, max_bytes)?;
    if value.is_empty() {
        return Err(DecodeError::InvalidField);
    }
    Ok(value)
}

pub(super) fn bounded_name(value: &str) -> Result<&str, DecodeError> {
    if value.is_empty()
        || value.len() > MAX_NAME_BYTES
        || !value.bytes().all(|byte| byte.is_ascii_graphic())
    {
        return Err(DecodeError::InvalidField);
    }
    Ok(value)
}
