#![doc = "Hash and hex encoding helpers for normalization."]
use super::*;
use crate::Cause;

pub(super) fn parse_hash(value: &str) -> Result<[u8; 32], Cause> {
    if value.len() == 64 {
        return crate::bytes32::decode_hex(value).ok_or(Cause::Hex);
    }
    crate::bytes32::decode_base64(value)
}

pub(super) fn hex(value: &[u8; 32]) -> String {
    crate::bytes32::encode_hex(value)
}

pub(super) fn decoder_description(object: &Map<String, Value>, names: &[&str]) -> Option<String> {
    names.iter().find_map(|name| optional_text(object, name))
}

pub(super) fn encode_component(value: &str) -> String {
    URL_SAFE_NO_PAD.encode(value.as_bytes())
}

pub(super) fn check_decoded_cardinality(
    protocol: SourceProtocol,
    dataset: DatasetKind,
    object: &Map<String, Value>,
    limits: SourceLimits,
) -> Result<(), NormalizeError> {
    let fields: &[&str] = if protocol == SourceProtocol::Lnd
        && matches!(dataset, DatasetKind::Payments | DatasetKind::Invoices)
    {
        &["inputs", "previous_outpoints", "outputs", "output_details"]
    } else {
        &[
            "inputs",
            "previous_outpoints",
            "outputs",
            "output_details",
            "htlcs",
        ]
    };
    let count = fields
        .iter()
        .filter_map(|field| object.get(*field).and_then(Value::as_array))
        .try_fold(0_usize, |count, values| count.checked_add(values.len()))
        .unwrap_or(usize::MAX);
    enforce_limit(
        "nested records",
        count,
        u64::try_from(limits.max_edges).unwrap_or(u64::MAX),
    )
}

pub(super) fn json_object(
    bytes: &[u8],
    protocol: SourceProtocol,
    dataset: DatasetKind,
) -> Result<Map<String, Value>, NormalizeError> {
    match crate::native_json::unique_value(bytes) {
        Ok(Value::Object(object)) => Ok(object),
        Ok(_) => Err(invalid(protocol, dataset, "expected object")),
        Err(error) => Err(json_object_error(error, bytes, protocol, dataset)),
    }
}

fn json_object_error(
    error: serde_json::Error,
    bytes: &[u8],
    protocol: SourceProtocol,
    dataset: DatasetKind,
) -> NormalizeError {
    match serde_json::from_slice::<Value>(bytes) {
        Err(error) => NormalizeError::InvalidJson(Cause::from(error)),
        Ok(_) => invalid_caused(
            protocol,
            dataset,
            "duplicate keys or unsupported JSON structure",
            Cause::from(error),
        ),
    }
}

pub(super) fn enforce_limit(
    resource: &'static str,
    actual: usize,
    limit: u64,
) -> Result<(), NormalizeError> {
    let actual = u64::try_from(actual).unwrap_or(u64::MAX);
    if actual > limit {
        return Err(NormalizeError::LimitExceeded {
            resource,
            actual,
            limit,
        });
    }
    Ok(())
}

pub(super) fn invalid(
    protocol: SourceProtocol,
    dataset: DatasetKind,
    detail: &str,
) -> NormalizeError {
    invalid_caused(protocol, dataset, detail, Cause::Rejected)
}

pub(super) fn invalid_caused(
    protocol: SourceProtocol,
    dataset: DatasetKind,
    detail: &str,
    cause: Cause,
) -> NormalizeError {
    NormalizeError::InvalidRecord {
        protocol,
        dataset,
        detail: detail.to_owned(),
        cause,
    }
}
