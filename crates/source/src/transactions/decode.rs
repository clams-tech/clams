#![doc = "Decoding of native node transactions and their identities."]
use super::{
    NativeOutputOwnership, NativePreviousOutPoint, NativeTransactionIdentity,
    NativeTransactionKind as Kind, NativeTransactionLimits, NativeTransactionObservation,
    NativeTransactionRecord, TransactionDecodeError as Error,
};
use crate::Cause;
use crate::{OriginalPayload, RecordEncoding};
use bitcoin::{OutPoint, Transaction, consensus, hex::FromHex};
use serde_json::{Map, Value};

#[doc = r" Decode one retained CLN or LND transaction object without confirmation,"]
#[doc = r" ownership, fee-payer, transaction-purpose, or active-chain inference."]
#[doc = r" Missing confirmation fields never discard a raw transaction."]
#[doc = r" # Errors"]
#[doc = r" Rejects exceeded byte bounds, invalid payload metadata, malformed JSON,"]
#[doc = r" duplicate keys and invalid raw bytes. The source's own transaction bytes are"]
#[doc = r" used as delivered. JSON nesting uses `serde_json`'s bounded parser."]
pub fn decode_native_transaction(
    payload: &OriginalPayload,
    kind: Kind,
    limits: NativeTransactionLimits,
) -> Result<NativeTransactionRecord, Error> {
    let identity = decode_native_transaction_identity(payload, kind, limits)?;
    let fields = crate::native_json::object(&payload.bytes).map_err(Error::InvalidJson)?;
    let NativeTransactionIdentity {
        transaction,
        raw_transaction,
        ..
    } = identity;
    let (output_ownership, observed, amount_sat, previous_outpoints) = match kind {
        Kind::ClnListTransactions => (
            transaction
                .output
                .iter()
                .enumerate()
                .map(|(index, _)| ownership(index, None))
                .collect::<Result<Vec<_>, _>>()?,
            NativeTransactionObservation {
                block_height: unsigned(&fields, "blockheight")?.map(i64::from),
                transaction_index: unsigned(&fields, "txindex")?,
                ..NativeTransactionObservation::default()
            },
            None,
            Vec::new(),
        ),
        Kind::LndGetTransactions => {
            let previous_outpoints = lnd_previous_outpoints(&fields, &transaction)?;
            (
                lnd_output_ownership(&fields, transaction.output.len())?,
                NativeTransactionObservation {
                    block_height: signed32(&fields, "block_height")?.map(i64::from),
                    block_hash: string(&fields, "block_hash")?
                        .filter(|s| !s.is_empty())
                        .map(|s| {
                            s.parse().map_err(|error| {
                                Error::InvalidField("block_hash", Cause::from(error))
                            })
                        })
                        .transpose()?,
                    confirmations: signed32(&fields, "num_confirmations")?,
                    timestamp_seconds: integer(&fields, "time_stamp")?,
                    transaction_index: None,
                },
                integer(&fields, "amount")?,
                previous_outpoints,
            )
        }
    };
    Ok(NativeTransactionRecord {
        kind,
        transaction,
        raw_transaction,
        observed,
        output_ownership,
        amount_sat,
        previous_outpoints,
    })
}

#[doc = r" Decodes the stable native transaction identity from complete raw bytes."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects invalid retention metadata, JSON, raw consensus bytes and byte bounds."]
pub fn decode_native_transaction_identity(
    payload: &OriginalPayload,
    kind: Kind,
    limits: NativeTransactionLimits,
) -> Result<NativeTransactionIdentity, Error> {
    if payload.bytes.len() > limits.max_payload_bytes {
        return Err(Error::PayloadTooLarge);
    }
    if payload.encoding != RecordEncoding::Json {
        return Err(Error::UnsupportedEncoding);
    }
    let fields = crate::native_json::object(&payload.bytes).map_err(Error::InvalidJson)?;
    let hex_field = match kind {
        Kind::ClnListTransactions => "rawtx",
        Kind::LndGetTransactions => "raw_tx_hex",
    };
    let hex = required_string(&fields, hex_field)?;
    if hex.len() / 2 > limits.max_transaction_bytes {
        return Err(Error::TransactionTooLarge);
    }
    let bytes = Vec::<u8>::from_hex(hex)
        .map_err(|error| Error::InvalidField(hex_field, Cause::from(error)))?;
    let transaction: Transaction = consensus::deserialize(&bytes)
        .map_err(|error| Error::InvalidTransaction(Cause::from(error)))?;
    Ok(NativeTransactionIdentity {
        kind,
        transaction,
        raw_transaction: bytes,
    })
}

fn lnd_previous_outpoints(
    raw: &Map<String, Value>,
    tx: &Transaction,
) -> Result<Vec<NativePreviousOutPoint>, Error> {
    let Some(rows) = raw.get("previous_outpoints") else {
        return Ok(Vec::new());
    };
    let rows = rows
        .as_array()
        .ok_or(Error::InvalidField("previous_outpoints", Cause::Rejected))?;
    if rows.len() != tx.input.len() {
        return Err(Error::ConflictingField("previous_outpoints"));
    }
    rows.iter()
        .zip(&tx.input)
        .zip(0_u32..)
        .map(|((value, input), input_index)| {
            let row = value
                .as_object()
                .ok_or(Error::InvalidField("previous_outpoints", Cause::Rejected))?;
            let reported_outpoint = string(row, "outpoint")?
                .map(|text| {
                    text.parse::<OutPoint>()
                        .map_err(|error| Error::InvalidField("outpoint", Cause::from(error)))
                })
                .transpose()?;
            let reported_ownership = row
                .get("is_our_output")
                .map(|value| {
                    value
                        .as_bool()
                        .ok_or(Error::InvalidField("is_our_output", Cause::Rejected))
                })
                .transpose()?;
            Ok(NativePreviousOutPoint {
                input_index,
                outpoint: input.previous_output,
                reported_outpoint,
                is_our_output: reported_outpoint.and(reported_ownership),
            })
        })
        .collect()
}

pub(crate) fn lnd_output_ownership(
    fields: &Map<String, Value>,
    output_count: usize,
) -> Result<Vec<NativeOutputOwnership>, Error> {
    let mut ownership = (0..output_count)
        .map(|index| ownership(index, None))
        .collect::<Result<Vec<_>, _>>()?;
    let Some(outputs) = fields.get("output_details") else {
        return Ok(ownership);
    };
    let outputs = outputs
        .as_array()
        .ok_or(Error::InvalidField("output_details", Cause::Rejected))?;
    for value in outputs {
        let row = value
            .as_object()
            .ok_or(Error::InvalidField("output_details", Cause::Rejected))?;
        let index = integer(row, "output_index")?.unwrap_or(0);
        let index = usize::try_from(index)
            .map_err(|error| Error::InvalidField("output_index", Cause::from(error)))?;
        let item = ownership
            .get_mut(index)
            .ok_or(Error::ConflictingField("output_index"))?;
        let assertion = row
            .get("is_our_address")
            .map(|value| {
                value
                    .as_bool()
                    .ok_or(Error::InvalidField("is_our_address", Cause::Rejected))
            })
            .transpose()?;
        if let Some(assertion) = assertion {
            if item
                .is_our_address
                .is_some_and(|existing| existing != assertion)
            {
                return Err(Error::ConflictingField("is_our_address"));
            }
            item.is_our_address = Some(assertion);
        }
    }
    Ok(ownership)
}

fn ownership(index: usize, value: Option<bool>) -> Result<NativeOutputOwnership, Error> {
    Ok(NativeOutputOwnership {
        output_index: u32::try_from(index)
            .map_err(|error| Error::InvalidField("output_index", Cause::from(error)))?,
        is_our_address: value,
    })
}
pub(super) fn string<'a>(
    fields: &'a Map<String, Value>,
    field: &'static str,
) -> Result<Option<&'a str>, Error> {
    fields
        .get(field)
        .map(|v| {
            v.as_str()
                .ok_or(Error::InvalidField(field, Cause::Rejected))
        })
        .transpose()
}
pub(super) fn required_string<'a>(
    fields: &'a Map<String, Value>,
    field: &'static str,
) -> Result<&'a str, Error> {
    string(fields, field)?.ok_or(Error::MissingField(field))
}
pub(super) fn integer(
    fields: &Map<String, Value>,
    field: &'static str,
) -> Result<Option<i64>, Error> {
    fields
        .get(field)
        .map(|v| match v {
            Value::Number(n) => n
                .as_i64()
                .ok_or(Error::InvalidField(field, Cause::Rejected)),
            Value::String(s)
                if !s.is_empty()
                    && s.strip_prefix('-')
                        .unwrap_or(s)
                        .bytes()
                        .all(|b| b.is_ascii_digit()) =>
            {
                s.parse()
                    .map_err(|error| Error::InvalidField(field, Cause::from(error)))
            }
            Value::String(_)
            | Value::Null
            | Value::Bool(_)
            | Value::Array(_)
            | Value::Object(_) => Err(Error::InvalidField(field, Cause::Rejected)),
        })
        .transpose()
}
pub(super) fn unsigned(
    fields: &Map<String, Value>,
    field: &'static str,
) -> Result<Option<u32>, Error> {
    integer(fields, field)?
        .map(|v| u32::try_from(v).map_err(|error| Error::InvalidField(field, Cause::from(error))))
        .transpose()
}
fn signed32(fields: &Map<String, Value>, field: &'static str) -> Result<Option<i32>, Error> {
    integer(fields, field)?
        .map(|v| i32::try_from(v).map_err(|error| Error::InvalidField(field, Cause::from(error))))
        .transpose()
}
