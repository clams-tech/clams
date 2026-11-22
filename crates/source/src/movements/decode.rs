#![doc = "Decoding of Core Lightning movement records."]
use super::{
    MAX_MOVEMENT_EXTRA_TAGS, MAX_MOVEMENT_STRING_BYTES, MovementAccount,
    MovementDecodeError as Error, MovementKind, NativeChainMovement, NativeMovementRecord,
};
use crate::Cause;
use crate::native_json::NativeAmountText;
use crate::{OriginalPayload, RecordEncoding};
use bitcoin::hashes::Hash as _;
use serde_json::{Map, Value};
use std::str::FromStr;

#[doc = r" Decode one retained native CLN movement object from the selected RPC collection."]
#[doc = r""]
#[doc = r" Unknown tags, accounts and extensions do not establish supported accounting"]
#[doc = r" meaning. Fee absence"]
#[doc = r" remains unknown, even though current CLN normally emits channel fees."]
#[doc = r" # Errors"]
#[doc = r" Rejects metadata mismatch, over-limit input, duplicate keys, excessive JSON"]
#[doc = r" nesting, missing required fields, invalid exact amounts and contradictory sides."]
pub fn decode_cln_movement_record(
    payload: &OriginalPayload,
    kind: MovementKind,
    max_bytes: usize,
) -> Result<NativeMovementRecord, Error> {
    validate_payload(payload, max_bytes)?;
    let fields = crate::native_json::object(&payload.bytes).map_err(Error::InvalidJson)?;
    decode_fields(&fields, kind)
}

#[doc = "Interprets already decoded native movement fields under the selected dataset contract."]
pub(crate) fn decode_fields(
    fields: &Map<String, Value>,
    kind: MovementKind,
) -> Result<NativeMovementRecord, Error> {
    let created_index = required_integer(fields, "created_index", NativeAmountText::Plain)?;
    if created_index == 0 {
        return Err(Error::InvalidField("created_index", Cause::Rejected));
    }
    let (credit_msat, debit_msat) = one_sided_amounts(fields)?;
    let chain = match kind {
        MovementKind::Channel => None,
        MovementKind::Chain => Some(chain(fields)?),
    };
    Ok(NativeMovementRecord {
        kind,
        created_index,
        account: account(required_string(fields, "account_id")?),
        credit_msat,
        debit_msat,
        timestamp: required_integer(fields, "timestamp", NativeAmountText::Plain)?,
        primary_tag: required_string(fields, "primary_tag")?.to_owned(),
        extra_tags: tags(fields, kind)?,
        fees_msat: integer(fields, "fees_msat", NativeAmountText::Msat)?,
        payment_hash: parsed(fields, "payment_hash")?,
        group_id: integer(fields, "group_id", NativeAmountText::Plain)?,
        part_id: integer(fields, "part_id", NativeAmountText::Plain)?,
        chain,
    })
}
fn validate_payload(payload: &OriginalPayload, max_bytes: usize) -> Result<(), Error> {
    if payload.bytes.len() > max_bytes {
        return Err(Error::PayloadTooLarge);
    }
    if payload.encoding != RecordEncoding::Json {
        return Err(Error::UnsupportedEncoding);
    }
    Ok(())
}
#[doc = r" Returns credit and debit, rejecting a movement that sets both sides."]
fn one_sided_amounts(fields: &Map<String, Value>) -> Result<(u64, u64), Error> {
    let credit_msat = required_integer(fields, "credit_msat", NativeAmountText::Msat)?;
    let debit_msat = required_integer(fields, "debit_msat", NativeAmountText::Msat)?;
    if credit_msat > 0 && debit_msat > 0 {
        return Err(Error::InvalidField("debit_msat", Cause::Rejected));
    }
    Ok((credit_msat, debit_msat))
}
fn chain(fields: &Map<String, Value>) -> Result<NativeChainMovement, Error> {
    let output_msat = required_integer(fields, "output_msat", NativeAmountText::Msat)?;
    if output_msat % 1000 != 0 {
        return Err(Error::InvalidField("output_msat", Cause::Rejected));
    }
    let peer_id = parsed(fields, "peer_id")?;
    if string(fields, "peer_id")?.is_some_and(|text| text.len() != 66) {
        return Err(Error::InvalidField("peer_id", Cause::Rejected));
    }
    Ok(NativeChainMovement {
        utxo: parsed(fields, "utxo")?.ok_or(Error::MissingField("utxo"))?,
        output_msat,
        spending_txid: parsed(fields, "spending_txid")?,
        blockheight: small_integer(fields, "blockheight")?
            .ok_or(Error::MissingField("blockheight"))?,
        originating_account: string(fields, "originating_account")?.map(account),
        output_count: small_integer(fields, "output_count")?,
        peer_id,
    })
}
fn account(text: &str) -> MovementAccount {
    match text {
        "wallet" => MovementAccount::Wallet,
        "external" => MovementAccount::External,
        _ => crate::bytes32::decode_hex(text).map_or_else(
            || MovementAccount::Unknown(text.to_owned()),
            |bytes| MovementAccount::Channel(bitcoin::hashes::sha256::Hash::from_byte_array(bytes)),
        ),
    }
}
fn tags(fields: &Map<String, Value>, kind: MovementKind) -> Result<Vec<String>, Error> {
    let Some(value) = fields.get("extra_tags") else {
        return match kind {
            MovementKind::Channel => Ok(Vec::new()),
            MovementKind::Chain => Err(Error::MissingField("extra_tags")),
        };
    };
    let values = value
        .as_array()
        .ok_or(Error::InvalidField("extra_tags", Cause::Rejected))?;
    if values.len() > MAX_MOVEMENT_EXTRA_TAGS {
        return Err(Error::InvalidField("extra_tags", Cause::Rejected));
    }
    values
        .iter()
        .map(|value| bounded_string(value, "extra_tags").map(str::to_owned))
        .collect()
}
fn bounded_string<'a>(value: &'a Value, field: &'static str) -> Result<&'a str, Error> {
    let text = value
        .as_str()
        .ok_or(Error::InvalidField(field, Cause::Rejected))?;
    if text.is_empty() || text.len() > MAX_MOVEMENT_STRING_BYTES {
        return Err(Error::InvalidField(field, Cause::Rejected));
    }
    Ok(text)
}
fn string<'a>(
    fields: &'a Map<String, Value>,
    field: &'static str,
) -> Result<Option<&'a str>, Error> {
    fields
        .get(field)
        .map(|value| bounded_string(value, field))
        .transpose()
}
fn required_string<'a>(
    fields: &'a Map<String, Value>,
    field: &'static str,
) -> Result<&'a str, Error> {
    string(fields, field)?.ok_or(Error::MissingField(field))
}
fn parsed<T: FromStr>(fields: &Map<String, Value>, field: &'static str) -> Result<Option<T>, Error>
where
    Cause: From<T::Err>,
{
    string(fields, field)?
        .map(|text| {
            text.parse()
                .map_err(|error| Error::InvalidField(field, Cause::from(error)))
        })
        .transpose()
}
fn integer(
    fields: &Map<String, Value>,
    field: &'static str,
    unit: NativeAmountText,
) -> Result<Option<u64>, Error> {
    fields
        .get(field)
        .map(|value| match value {
            Value::Number(number) => number
                .as_u64()
                .ok_or(Error::InvalidField(field, Cause::Rejected)),
            Value::String(text) if unit == NativeAmountText::Msat => {
                let digits = crate::native_json::strip_msat_suffix(text);
                if digits.len() > 20 {
                    return Err(Error::InvalidField(field, Cause::Rejected));
                }
                crate::native_json::parse_ascii_u64(digits)
                    .ok_or(Error::InvalidField(field, Cause::Rejected))
            }
            Value::String(_)
            | Value::Null
            | Value::Bool(_)
            | Value::Array(_)
            | Value::Object(_) => Err(Error::InvalidField(field, Cause::Rejected)),
        })
        .transpose()
}
fn required_integer(
    fields: &Map<String, Value>,
    field: &'static str,
    unit: NativeAmountText,
) -> Result<u64, Error> {
    integer(fields, field, unit)?.ok_or(Error::MissingField(field))
}
fn small_integer(fields: &Map<String, Value>, field: &'static str) -> Result<Option<u32>, Error> {
    integer(fields, field, NativeAmountText::Plain)?
        .map(|value| {
            u32::try_from(value).map_err(|error| Error::InvalidField(field, Cause::from(error)))
        })
        .transpose()
}
