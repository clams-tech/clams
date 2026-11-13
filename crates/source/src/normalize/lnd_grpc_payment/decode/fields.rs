#![doc = r" Exact scalar conversions for native payment protobuf fields."]

use super::super::super::{
    Amount, ExactAmount, NormalizeError, Timestamp, invalid, invalid_caused, timestamp_from_nanos,
};
use super::super::{DATASET, PROTOCOL};
use crate::Cause;

#[doc = r" A signed native nanosecond field that must be a positive Unix time."]
pub(super) fn positive_nanos(value: i64, name: &'static str) -> Result<Timestamp, NormalizeError> {
    if value <= 0 {
        return Err(invalid(
            PROTOCOL,
            DATASET,
            &format!("{name} must be positive"),
        ));
    }
    let nanos = u64::try_from(value).map_err(|error| {
        invalid_caused(
            PROTOCOL,
            DATASET,
            &format!("{name} must be positive"),
            Cause::from(error),
        )
    })?;
    timestamp_from_nanos(nanos)
}

#[doc = r" A signed native nanosecond field where zero means absent."]
pub(super) fn optional_nanos(value: i64) -> Result<Option<Timestamp>, NormalizeError> {
    let Ok(nanos) = u64::try_from(value) else {
        return Err(invalid(
            PROTOCOL,
            DATASET,
            "resolve_time_ns must not be negative",
        ));
    };
    if nanos == 0 {
        return Ok(None);
    }
    Ok(Some(timestamp_from_nanos(nanos)?))
}

#[doc = r" A signed native millisatoshi amount that must be non-negative."]
pub(super) fn msat_field(value: i64, name: &'static str) -> Result<ExactAmount, NormalizeError> {
    let msats = u64::try_from(value).map_err(|error| {
        invalid_caused(
            PROTOCOL,
            DATASET,
            &format!("{name} must be non-negative"),
            Cause::from(error),
        )
    })?;
    Ok(ExactAmount::new(Amount::from_msats(msats)))
}

#[doc = r" A signed native millisatoshi amount where zero means absent."]
pub(super) fn optional_msat_field(
    value: i64,
    name: &'static str,
) -> Result<Option<ExactAmount>, NormalizeError> {
    let Ok(msats) = u64::try_from(value) else {
        return Err(invalid(
            PROTOCOL,
            DATASET,
            &format!("{name} must be non-negative"),
        ));
    };
    if msats == 0 {
        return Ok(None);
    }
    Ok(Some(ExactAmount::new(Amount::from_msats(msats))))
}

#[doc = r" Parses a hex field emitted by LND's protobuf JSON convention."]
pub(super) fn hex32(value: &str) -> Result<Option<[u8; 32]>, NormalizeError> {
    if value.is_empty() {
        return Ok(None);
    }
    let bytes = crate::bytes32::decode_hex(value)
        .ok_or_else(|| invalid(PROTOCOL, DATASET, "invalid payment hex field"))?;
    Ok(Some(bytes))
}
