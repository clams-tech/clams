#![doc = "Validates mapped movement fields using the source rules for native coin movements."]

use super::{RowError, fields::Fields};
use crate::Cause;
use crate::movements::{MovementKind, NativeMovementRecord};
use serde_json::{Map, Value};

pub(super) fn movement(
    fields: &Fields<'_>,
    kind: MovementKind,
) -> Result<NativeMovementRecord, RowError> {
    let mut mapped = Map::new();
    for name in ["created_index", "timestamp", "credit_msat", "debit_msat"] {
        mapped.insert(name.to_owned(), fields.required_parsed::<u64>(name)?.into());
    }
    for name in ["fees_msat", "group_id", "part_id"] {
        number(&mut mapped, fields, name)?;
    }
    for name in ["account_id", "primary_tag"] {
        mapped.insert(name.to_owned(), fields.required(name)?.into());
    }
    text(&mut mapped, fields, "payment_hash");
    if kind == MovementKind::Chain {
        for name in ["blockheight", "output_msat", "output_count"] {
            number(&mut mapped, fields, name)?;
        }
        for name in ["utxo", "spending_txid", "originating_account", "peer_id"] {
            text(&mut mapped, fields, name);
        }
    }
    if let Some(tags) = fields.value("extra_tags") {
        let tags: Vec<String> = serde_json::from_str(tags)
            .map_err(|error| fields.caused("extra_tags", Cause::from(error)))?;
        mapped.insert("extra_tags".to_owned(), tags.into());
    }
    crate::movements::decode_fields(&mapped, kind).map_err(|error| match error {
        crate::movements::MovementDecodeError::MissingField(field) => fields.invalid(field),
        crate::movements::MovementDecodeError::InvalidField(field, cause) => {
            fields.caused(field, cause)
        }
        crate::movements::MovementDecodeError::InvalidJson(cause) => {
            fields.caused("movement", cause)
        }
        crate::movements::MovementDecodeError::UnsupportedEncoding
        | crate::movements::MovementDecodeError::PayloadTooLarge => {
            fields.caused("movement", Cause::Nested)
        }
    })
}

fn number(
    mapped: &mut Map<String, Value>,
    fields: &Fields<'_>,
    name: &'static str,
) -> Result<(), RowError> {
    if let Some(number) = fields.parse::<u64>(name)? {
        mapped.insert(name.to_owned(), number.into());
    }
    Ok(())
}

fn text(mapped: &mut Map<String, Value>, fields: &Fields<'_>, name: &str) {
    if let Some(value) = fields.value(name) {
        mapped.insert(name.to_owned(), value.into());
    }
}
