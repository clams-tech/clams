#![doc = r" Exact protobuf-to-neutral native transaction decoding for LND gRPC rows."]

use super::{
    NativeOutputOwnership, NativePreviousOutPoint, NativeTransactionKind, NativeTransactionLimits,
    NativeTransactionObservation, NativeTransactionRecord, TransactionDecodeError,
};
use crate::Cause;
use crate::lnd_grpc::{ScanError, TRANSACTION_SCALARS, scan};
use bitcoin::{BlockHash, OutPoint, consensus, hex::FromHex};
use lnd_rs::proto::lnrpc::Transaction;
use prost::Message;

const OUTPUT_DETAIL_SCALARS: &[u32] = &[1, 2, 3, 4, 5, 6];
const PREVIOUS_OUTPOINT_SCALARS: &[u32] = &[1, 2];

#[doc = r" Decodes one exact retained `lnrpc.Transaction` row into the neutral LND"]
#[doc = r" native transaction contract used by the wallet replay adapter."]
#[doc = r""]
#[doc = r" This preserves the exact decoded consensus transaction and raw bytes,"]
#[doc = r" reports protobuf scalar presence for block metadata, and reads"]
#[doc = r" `is_our_address` from the nested wire bytes so absent and explicit false"]
#[doc = r" remain distinct. Previous outpoint rows are paired in order with the"]
#[doc = r" consensus inputs. The original protobuf row remains the"]
#[doc = r" caller's retained evidence and is not re-encoded or converted to JSON."]
#[doc = r" Native block metadata remains an observation; this function makes no chain"]
#[doc = r" membership or confirmation inference."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects row/transaction bounds, malformed or duplicate protobuf fields,"]
#[doc = r" invalid consensus bytes and unpairable previous-outpoint or output rows."]
pub fn decode_lnd_grpc_native_transaction(
    row_bytes: &[u8],
    limits: NativeTransactionLimits,
) -> Result<NativeTransactionRecord, TransactionDecodeError> {
    if row_bytes.len() > limits.max_payload_bytes {
        return Err(TransactionDecodeError::PayloadTooLarge);
    }

    let (mut output_rows, mut previous_rows) = (Vec::new(), Vec::new());
    let (
        mut amount_present,
        mut block_hash_present,
        mut height_present,
        mut confirmations_present,
        mut time_present,
    ) = (false, false, false, false, false);
    scan::<_, ScanError>(row_bytes, TRANSACTION_SCALARS, |field, value| {
        match field {
            2 => amount_present = true,
            3 => confirmations_present = true,
            4 => block_hash_present = true,
            5 => height_present = true,
            6 => time_present = true,
            11 => output_rows.push(
                value
                    .as_bytes()
                    .ok_or(ScanError::InvalidWire(Cause::Rejected))?,
            ),
            12 => previous_rows.push(
                value
                    .as_bytes()
                    .ok_or(ScanError::InvalidWire(Cause::Rejected))?,
            ),
            _ => {}
        }
        Ok(())
    })
    .map_err(|error| TransactionDecodeError::InvalidProtobuf(Cause::from(error)))?;

    let message = Transaction::decode(row_bytes)
        .map_err(|error| TransactionDecodeError::InvalidProtobuf(Cause::from(error)))?;
    if output_rows.len() != message.output_details.len()
        || previous_rows.len() != message.previous_outpoints.len()
    {
        return Err(TransactionDecodeError::InvalidProtobuf(Cause::Rejected));
    }

    let (raw_transaction, transaction) = consensus_transaction(&message, limits)?;

    let previous_outpoints = validate_previous_outpoints(&previous_rows, &message, &transaction)?;
    let output_ownership = decode_output_ownership(&output_rows, &message, &transaction)?;
    let block_hash = block_hash(block_hash_present, &message.block_hash)?;
    let observed = NativeTransactionObservation {
        block_height: height_present.then_some(i64::from(message.block_height)),
        block_hash,
        confirmations: confirmations_present.then_some(message.num_confirmations),
        timestamp_seconds: time_present.then_some(message.time_stamp),
        transaction_index: None,
    };

    Ok(NativeTransactionRecord {
        kind: NativeTransactionKind::LndGetTransactions,
        transaction,
        raw_transaction,
        observed,
        output_ownership,
        amount_sat: amount_present.then_some(message.amount),
        previous_outpoints,
    })
}

#[doc = r" Decodes bounded raw consensus bytes ."]
fn consensus_transaction(
    message: &Transaction,
    limits: NativeTransactionLimits,
) -> Result<(Vec<u8>, bitcoin::Transaction), TransactionDecodeError> {
    let transaction_hex = &message.raw_tx_hex;
    if transaction_hex.len().div_ceil(2) > limits.max_transaction_bytes {
        return Err(TransactionDecodeError::TransactionTooLarge);
    }
    let raw_transaction = Vec::<u8>::from_hex(transaction_hex)
        .map_err(|error| TransactionDecodeError::InvalidField("raw_tx_hex", Cause::from(error)))?;
    let transaction: bitcoin::Transaction = consensus::deserialize(&raw_transaction)
        .map_err(|error| TransactionDecodeError::InvalidTransaction(Cause::from(error)))?;
    Ok((raw_transaction, transaction))
}

fn block_hash(present: bool, text: &str) -> Result<Option<BlockHash>, TransactionDecodeError> {
    if present && !text.is_empty() {
        Ok(Some(text.parse::<BlockHash>().map_err(|error| {
            TransactionDecodeError::InvalidField("block_hash", Cause::from(error))
        })?))
    } else {
        Ok(None)
    }
}

fn validate_previous_outpoints(
    rows: &[&[u8]],
    message: &Transaction,
    transaction: &bitcoin::Transaction,
) -> Result<Vec<NativePreviousOutPoint>, TransactionDecodeError> {
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    if rows.len() != transaction.input.len() {
        return Err(TransactionDecodeError::ConflictingField(
            "previous_outpoints",
        ));
    }
    rows.iter()
        .zip(&message.previous_outpoints)
        .zip(&transaction.input)
        .enumerate()
        .map(|(index, ((bytes, reported), input))| {
            let mut outpoint_present = false;
            scan::<_, ScanError>(bytes, PREVIOUS_OUTPOINT_SCALARS, |field, value| {
                match field {
                    1 => {
                        value
                            .as_bytes()
                            .map(|_| ())
                            .ok_or(ScanError::InvalidWire(Cause::Rejected))?;
                        outpoint_present = true;
                    }
                    2 => {
                        value
                            .as_varint()
                            .map(|_| ())
                            .ok_or(ScanError::InvalidWire(Cause::Rejected))?;
                    }
                    _ => {}
                }
                Ok(())
            })
            .map_err(|error| TransactionDecodeError::InvalidProtobuf(Cause::from(error)))?;
            if !outpoint_present {
                return Err(TransactionDecodeError::MissingField("outpoint"));
            }
            let reported_outpoint = reported.outpoint.parse::<OutPoint>().map_err(|error| {
                TransactionDecodeError::InvalidField("outpoint", Cause::from(error))
            })?;
            Ok(NativePreviousOutPoint {
                input_index: u32::try_from(index).map_err(|error| {
                    TransactionDecodeError::InvalidField("input_index", Cause::from(error))
                })?,
                outpoint: input.previous_output,
                reported_outpoint: Some(reported_outpoint),

                is_our_output: Some(reported.is_our_output),
            })
        })
        .collect()
}

fn decode_output_ownership(
    rows: &[&[u8]],
    message: &Transaction,
    transaction: &bitcoin::Transaction,
) -> Result<Vec<NativeOutputOwnership>, TransactionDecodeError> {
    let mut ownership = transaction
        .output
        .iter()
        .enumerate()
        .map(|(index, _)| {
            Ok(NativeOutputOwnership {
                output_index: u32::try_from(index).map_err(|error| {
                    TransactionDecodeError::InvalidField("output_index", Cause::from(error))
                })?,
                is_our_address: None,
            })
        })
        .collect::<Result<Vec<_>, TransactionDecodeError>>()?;
    for (bytes, detail) in rows.iter().zip(&message.output_details) {
        let wire = scan_output_detail(bytes)?;
        let index = usize::try_from(wire.output_index.unwrap_or(0)).map_err(|error| {
            TransactionDecodeError::InvalidField("output_index", Cause::from(error))
        })?;
        if index >= transaction.output.len() {
            return Err(TransactionDecodeError::ConflictingField("output_index"));
        }

        let assertion = wire.ownership_present.unwrap_or(detail.is_our_address);
        let existing = ownership
            .get(index)
            .ok_or(TransactionDecodeError::ConflictingField("output_index"))?;
        if existing
            .is_our_address
            .is_some_and(|existing| existing != assertion)
        {
            return Err(TransactionDecodeError::ConflictingField("is_our_address"));
        }
        let slot = ownership
            .get_mut(index)
            .ok_or(TransactionDecodeError::ConflictingField("output_index"))?;
        slot.is_our_address = Some(assertion);
    }
    Ok(ownership)
}

#[doc = r" Scalar presence read from the exact nested `OutputDetail` wire bytes."]
struct OutputDetailWire {
    output_index: Option<i64>,
    ownership_present: Option<bool>,
}

fn scan_output_detail(bytes: &[u8]) -> Result<OutputDetailWire, TransactionDecodeError> {
    let mut wire = OutputDetailWire {
        output_index: None,
        ownership_present: None,
    };
    scan::<_, ScanError>(bytes, OUTPUT_DETAIL_SCALARS, |field, value| {
        match field {
            4 => {
                wire.output_index = Some(signed_varint(
                    value
                        .as_varint()
                        .ok_or(ScanError::InvalidWire(Cause::Rejected))?,
                ));
            }
            6 => {
                wire.ownership_present = Some(
                    value
                        .as_varint()
                        .ok_or(ScanError::InvalidWire(Cause::Rejected))?
                        != 0,
                );
            }
            _ => {}
        }
        Ok(())
    })
    .map_err(|error| TransactionDecodeError::InvalidProtobuf(Cause::from(error)))?;
    Ok(wire)
}

#[doc = r" Protobuf `int64` varints encode negative values using their two's-complement bits."]
const fn signed_varint(value: u64) -> i64 {
    i64::from_ne_bytes(value.to_ne_bytes())
}
