#![doc = "Normalization of native on-chain transactions."]
use super::{
    Amount, BTreeSet, DatasetKind, DecodedFact, DecodedRecord, ExactAmount, Map, NormalizeError,
    OnchainInputFact, OnchainOutputFact, OnchainTransactionFact, SourceProtocol, SourceRecordId,
    Value, hex, invalid, invalid_caused, optional_hash_field, optional_msat_field, optional_text,
    optional_timestamp, optional_u64, parse_hash,
};
use crate::Cause;
use crate::{OriginalPayload, RecordEncoding};

pub(super) fn decode_transaction(
    object: &Map<String, Value>,
    protocol: SourceProtocol,
) -> Result<DecodedRecord, NormalizeError> {
    let dataset = DatasetKind::Transactions;
    let txid = optional_hash_field(object, "txid", protocol, dataset)?
        .or(optional_hash_field(object, "tx_hash", protocol, dataset)?)
        .ok_or_else(|| invalid(protocol, dataset, "missing txid/tx_hash"))?;
    decode_transaction_with_txid(object, protocol, txid)
}

fn decode_transaction_with_txid(
    object: &Map<String, Value>,
    protocol: SourceProtocol,
    txid: [u8; 32],
) -> Result<DecodedRecord, NormalizeError> {
    let dataset = DatasetKind::Transactions;
    let block_height_field = match protocol {
        SourceProtocol::Lnd => "block_height",
        SourceProtocol::Cln
        | SourceProtocol::Nwc
        | SourceProtocol::Phoenixd
        | SourceProtocol::LightningCsv => "blockheight",
    };
    let block_height = optional_u64(object, block_height_field, protocol, dataset)?
        .map(|value| {
            u32::try_from(value).map_err(|error| {
                invalid_caused(
                    protocol,
                    dataset,
                    "block height exceeds u32",
                    Cause::from(error),
                )
            })
        })
        .transpose()?;
    let confirmations = optional_u64(object, "num_confirmations", protocol, dataset)?
        .map(|value| {
            u32::try_from(value).map_err(|error| {
                invalid_caused(
                    protocol,
                    dataset,
                    "confirmations exceed u32",
                    Cause::from(error),
                )
            })
        })
        .transpose()?;
    let timestamp = optional_timestamp(
        object,
        if protocol == SourceProtocol::Lnd {
            "time_stamp"
        } else {
            "timestamp"
        },
        protocol,
        dataset,
    )?;
    let inputs = decode_transaction_inputs(object, protocol)?;
    let outputs = decode_transaction_outputs(object, protocol)?;
    let mut prevouts = BTreeSet::new();
    if inputs
        .iter()
        .any(|input| !prevouts.insert((input.previous_txid, input.previous_output_index)))
    {
        return Err(invalid(
            protocol,
            dataset,
            "duplicate transaction input prevout",
        ));
    }
    let mut indexes = BTreeSet::new();
    if outputs
        .iter()
        .any(|output| !indexes.insert(output.output_index))
    {
        return Err(invalid(
            protocol,
            dataset,
            "duplicate transaction output index",
        ));
    }
    Ok(DecodedRecord {
        source_id: SourceRecordId::new(&format!(
            "{}-transaction:{}",
            protocol.as_str(),
            hex(&txid)
        ))?,
        source_order: None,
        source_event_time: timestamp,
        fact: DecodedFact::Transaction(OnchainTransactionFact {
            txid,
            block_hash: optional_hash_field(
                object,
                if protocol == SourceProtocol::Lnd {
                    "block_hash"
                } else {
                    "blockhash"
                },
                protocol,
                dataset,
            )?,
            block_height,
            confirmations,
            timestamp,
            inputs,
            outputs,
        }),
    })
}

pub(super) fn decode_lnd_transaction(
    object: &Map<String, Value>,
    bytes: &[u8],
    limits: super::SourceLimits,
) -> Result<DecodedRecord, NormalizeError> {
    let txid = lnd_transaction_txid(bytes, limits)?;
    decode_transaction_with_txid(object, SourceProtocol::Lnd, txid)
}

pub(super) fn lnd_transaction_metadata(
    bytes: &[u8],
    limits: super::SourceLimits,
) -> Result<SourceRecordId, NormalizeError> {
    let txid = lnd_transaction_txid(bytes, limits)?;
    Ok(SourceRecordId::new(&format!(
        "lnd-transaction:{}",
        hex(&txid)
    ))?)
}

fn lnd_transaction_txid(
    bytes: &[u8],
    limits: super::SourceLimits,
) -> Result<[u8; 32], NormalizeError> {
    let max_payload_bytes = usize::try_from(limits.max_payload_bytes).unwrap_or(usize::MAX);
    let payload = OriginalPayload::new(bytes.to_vec(), RecordEncoding::Json);
    let identity = crate::transactions::decode_native_transaction_identity(
        &payload,
        crate::transactions::NativeTransactionKind::LndGetTransactions,
        crate::transactions::NativeTransactionLimits {
            max_payload_bytes,
            max_transaction_bytes: max_payload_bytes,
        },
    )
    .map_err(|error| NormalizeError::InvalidRecord {
        protocol: SourceProtocol::Lnd,
        dataset: DatasetKind::Transactions,
        detail: error.to_string(),
        cause: Cause::Rejected,
    })?;
    let display = identity.transaction().compute_txid().to_string();
    crate::bytes32::decode_hex(&display).ok_or_else(|| {
        invalid(
            SourceProtocol::Lnd,
            DatasetKind::Transactions,
            "invalid consensus transaction hash",
        )
    })
}

#[doc = r" Selects the protocol's input or output array; `keys` is `(LND key, other key)`."]
fn transaction_rows<'a>(
    object: &'a Map<String, Value>,
    protocol: SourceProtocol,
    keys: (&str, &str),
) -> Result<Option<&'a Vec<Value>>, NormalizeError> {
    let key = match protocol {
        SourceProtocol::Lnd => keys.0,
        SourceProtocol::Cln
        | SourceProtocol::Nwc
        | SourceProtocol::Phoenixd
        | SourceProtocol::LightningCsv => keys.1,
    };
    object
        .get(key)
        .map(|values| {
            values.as_array().ok_or_else(|| {
                invalid(
                    protocol,
                    DatasetKind::Transactions,
                    &format!("transaction {key} must be an array"),
                )
            })
        })
        .transpose()
}

pub(super) fn decode_transaction_inputs(
    object: &Map<String, Value>,
    protocol: SourceProtocol,
) -> Result<Vec<OnchainInputFact>, NormalizeError> {
    let dataset = DatasetKind::Transactions;
    let Some(values) = transaction_rows(object, protocol, ("previous_outpoints", "inputs"))? else {
        return Ok(Vec::new());
    };
    values
        .iter()
        .map(|value| {
            let input = value
                .as_object()
                .ok_or_else(|| invalid(protocol, dataset, "transaction input must be an object"))?;
            if protocol == SourceProtocol::Lnd {
                let outpoint = optional_text(input, "outpoint")
                    .ok_or_else(|| invalid(protocol, dataset, "missing previous outpoint"))?;
                let (txid, output_index) = outpoint
                    .rsplit_once(':')
                    .ok_or_else(|| invalid(protocol, dataset, "invalid previous outpoint"))?;
                let previous_txid = parse_hash(txid).map_err(|cause| {
                    invalid_caused(
                        protocol,
                        dataset,
                        "invalid previous outpoint transaction hash",
                        cause,
                    )
                })?;
                let previous_output_index = output_index.parse::<u32>().map_err(|error| {
                    invalid_caused(
                        protocol,
                        dataset,
                        "invalid previous outpoint index",
                        Cause::from(error),
                    )
                })?;
                return Ok(OnchainInputFact {
                    previous_txid,
                    previous_output_index,
                });
            }
            let previous_txid = optional_hash_field(input, "txid", protocol, dataset)?
                .or(optional_hash_field(input, "tx_hash", protocol, dataset)?)
                .ok_or_else(|| invalid(protocol, dataset, "missing previous input txid"))?;
            let output_index = optional_u64(input, "output_index", protocol, dataset)?
                .or(optional_u64(input, "index", protocol, dataset)?)
                .or(optional_u64(input, "vout", protocol, dataset)?)
                .ok_or_else(|| invalid(protocol, dataset, "missing previous output index"))?;
            Ok(OnchainInputFact {
                previous_txid,
                previous_output_index: u32::try_from(output_index).map_err(|error| {
                    invalid_caused(
                        protocol,
                        dataset,
                        "previous output index exceeds u32",
                        Cause::from(error),
                    )
                })?,
            })
        })
        .collect()
}

pub(super) fn decode_transaction_outputs(
    object: &Map<String, Value>,
    protocol: SourceProtocol,
) -> Result<Vec<OnchainOutputFact>, NormalizeError> {
    let dataset = DatasetKind::Transactions;
    let Some(values) = transaction_rows(object, protocol, ("output_details", "outputs"))? else {
        return Ok(Vec::new());
    };
    values
        .iter()
        .map(|value| {
            let output = value.as_object().ok_or_else(|| {
                invalid(protocol, dataset, "transaction output must be an object")
            })?;
            let index = optional_u64(output, "output_index", protocol, dataset)?
                .or(optional_u64(output, "index", protocol, dataset)?)
                .or(optional_u64(output, "vout", protocol, dataset)?)
                .ok_or_else(|| invalid(protocol, dataset, "missing transaction output index"))?;
            let amount = optional_msat_field(output, "amount_msat", protocol, dataset)?
                .or(optional_u64(output, "amount_sat", protocol, dataset)?
                    .map(|sats| ExactAmount::new(Amount::from_sats(sats))))
                .or(optional_u64(output, "amount", protocol, dataset)?
                    .map(|sats| ExactAmount::new(Amount::from_sats(sats))));
            Ok(OnchainOutputFact {
                output_index: u32::try_from(index).map_err(|error| {
                    invalid_caused(
                        protocol,
                        dataset,
                        "transaction output index exceeds u32",
                        Cause::from(error),
                    )
                })?,
                address: optional_text(output, "address"),
                amount,
            })
        })
        .collect()
}
