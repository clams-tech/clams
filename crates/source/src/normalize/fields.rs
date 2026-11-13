#![doc = "Typed field extraction from native JSON objects."]
use super::{
    Amount, DatasetKind, EntityStatus, ExactAmount, Map, NormalizeError, SourceProtocol, Value,
    invalid, invalid_caused, parse_hash,
};

pub(super) fn status(
    object: &Map<String, Value>,
    protocol: SourceProtocol,
    dataset: DatasetKind,
    accepted: &[(&str, EntityStatus)],
) -> Result<EntityStatus, NormalizeError> {
    let field = if protocol == SourceProtocol::Lnd && dataset == DatasetKind::Invoices {
        "state"
    } else {
        "status"
    };
    let source = object
        .get(field)
        .and_then(Value::as_str)
        .ok_or_else(|| invalid(protocol, dataset, "missing string status/state"))?;
    accepted
        .iter()
        .find_map(|(name, value)| (*name == source).then_some(*value))
        .ok_or_else(|| invalid(protocol, dataset, &format!("unknown status {source}")))
}

pub(super) fn text_field(
    object: &Map<String, Value>,
    field: &'static str,
    protocol: SourceProtocol,
    dataset: DatasetKind,
) -> Result<String, NormalizeError> {
    optional_text(object, field)
        .ok_or_else(|| invalid(protocol, dataset, &format!("missing string {field}")))
}

pub(super) fn text_or_integer_field(
    object: &Map<String, Value>,
    field: &'static str,
    protocol: SourceProtocol,
    dataset: DatasetKind,
) -> Result<String, NormalizeError> {
    match object.get(field) {
        Some(Value::String(value)) if !value.is_empty() => Ok(value.clone()),
        Some(Value::Number(value)) if value.as_u64().is_some() => Ok(value.to_string()),
        _ => Err(invalid(
            protocol,
            dataset,
            &format!("missing string/integer {field}"),
        )),
    }
}

pub(super) fn optional_text(object: &Map<String, Value>, field: &str) -> Option<String> {
    object
        .get(field)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
}

pub(super) fn u64_field(
    object: &Map<String, Value>,
    field: &'static str,
    protocol: SourceProtocol,
    dataset: DatasetKind,
) -> Result<u64, NormalizeError> {
    optional_u64(object, field, protocol, dataset)?
        .ok_or_else(|| invalid(protocol, dataset, &format!("missing integer {field}")))
}

pub(super) fn optional_u64(
    object: &Map<String, Value>,
    field: &'static str,
    protocol: SourceProtocol,
    dataset: DatasetKind,
) -> Result<Option<u64>, NormalizeError> {
    let Some(value) = object.get(field) else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(None);
    }
    value
        .as_u64()
        .or_else(|| crate::native_json::parse_signless_u64(value.as_str()?))
        .map(Some)
        .ok_or_else(|| {
            invalid(
                protocol,
                dataset,
                &format!("invalid unsigned integer {field}"),
            )
        })
}

pub(super) fn msat_field(
    object: &Map<String, Value>,
    field: &'static str,
    protocol: SourceProtocol,
    dataset: DatasetKind,
) -> Result<ExactAmount, NormalizeError> {
    optional_msat_field(object, field, protocol, dataset)?.ok_or_else(|| {
        invalid(
            protocol,
            dataset,
            &format!("missing millisatoshi amount {field}"),
        )
    })
}

pub(super) fn optional_msat_field(
    object: &Map<String, Value>,
    field: &'static str,
    protocol: SourceProtocol,
    dataset: DatasetKind,
) -> Result<Option<ExactAmount>, NormalizeError> {
    let Some(value) = object.get(field) else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(None);
    }
    let parsed = crate::native_json::parse_msat_scalar(value)
        .or_else(|| {
            value
                .as_object()
                .and_then(|map| map.get("msat"))
                .and_then(Value::as_u64)
        })
        .ok_or_else(|| {
            invalid(
                protocol,
                dataset,
                &format!("invalid millisatoshi amount {field}"),
            )
        })?;
    Ok(Some(ExactAmount::new(Amount::from_msats(parsed))))
}

pub(super) fn hash_field(
    object: &Map<String, Value>,
    field: &'static str,
    protocol: SourceProtocol,
    dataset: DatasetKind,
) -> Result<[u8; 32], NormalizeError> {
    optional_hash_field(object, field, protocol, dataset)?
        .ok_or_else(|| invalid(protocol, dataset, &format!("missing 32-byte hex {field}")))
}

pub(super) fn optional_hash_field(
    object: &Map<String, Value>,
    field: &'static str,
    protocol: SourceProtocol,
    dataset: DatasetKind,
) -> Result<Option<[u8; 32]>, NormalizeError> {
    let Some(value) = optional_text(object, field) else {
        return Ok(None);
    };
    parse_hash(&value).map(Some).map_err(|cause| {
        invalid_caused(
            protocol,
            dataset,
            &format!("invalid 32-byte hex {field}"),
            cause,
        )
    })
}
