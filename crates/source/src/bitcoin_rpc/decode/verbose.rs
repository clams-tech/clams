#![doc = "Verbose transaction and blockchain info decoding for Bitcoin Core RPC."]
use super::{DecodeError, Response, expected_transaction, hash, u32_field};
use crate::Cause;
use crate::SpentOutput;
use bitcoin::{Amount, BlockHash, Denomination, ScriptBuf, Transaction, TxOut};
use serde_json::{Value, value::RawValue};

#[doc = r" A transaction returned by verbose `getrawtransaction`."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransactionDetail {
    #[doc = r" Full consensus transaction, including witness."]
    pub transaction: Transaction,
    #[doc = r" Containing block, absent while the transaction is unconfirmed."]
    pub block: Option<TransactionBlock>,
    #[doc = r" Outputs the transaction spends, one per non-coinbase input in input order;"]
    #[doc = r" absent when the node omitted any of their prevouts, as a pruned node"]
    #[doc = r" without undo data does."]
    pub spent_outputs: Option<Vec<SpentOutput>>,
}

#[doc = r" Block coordinates the provider reports for a confirmed transaction."]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TransactionBlock {
    #[doc = r" Containing block hash."]
    pub hash: BlockHash,
    #[doc = r" Containing block header time."]
    pub time: u32,
}

pub(super) fn blockchain_info(value: &Value) -> Result<Response, DecodeError> {
    let object = value
        .as_object()
        .ok_or(DecodeError::InvalidField(Cause::Rejected))?;
    Ok(Response::BlockchainInfo {
        height: u32_field(object, "blocks")?,
        best_block_hash: hash(
            object
                .get("bestblockhash")
                .ok_or(DecodeError::InvalidField(Cause::Rejected))?,
        )?,
    })
}

pub(super) fn transaction_detail(
    value: &Value,
    raw_bytes: &[u8],
) -> Result<TransactionDetail, DecodeError> {
    let object = value
        .as_object()
        .ok_or(DecodeError::InvalidField(Cause::Rejected))?;
    let transaction = expected_transaction(
        object
            .get("hex")
            .ok_or(DecodeError::InvalidField(Cause::Rejected))?,
    )?;
    let block = match (object.get("blockhash"), object.get("blocktime")) {
        (None, None) => None,
        (Some(block_hash), Some(_)) => Some(TransactionBlock {
            hash: hash(block_hash)?,
            time: u32_field(object, "blocktime")?,
        }),
        (Some(_), None) | (None, Some(_)) => {
            return Err(DecodeError::InvalidField(Cause::Rejected));
        }
    };
    let spent_outputs = spent_outputs(object, &transaction, raw_bytes)?;
    Ok(TransactionDetail {
        transaction,
        block,
        spent_outputs,
    })
}

#[derive(serde::Deserialize)]
struct RawDetailEnvelope<'a> {
    #[serde(borrow)]
    result: Option<RawDetailResult<'a>>,
}

#[derive(serde::Deserialize)]
struct RawDetailResult<'a> {
    #[serde(borrow, default)]
    vin: Vec<RawDetailInput<'a>>,
}

#[derive(serde::Deserialize)]
struct RawDetailInput<'a> {
    #[serde(borrow)]
    prevout: Option<RawDetailPrevout<'a>>,
}

#[derive(serde::Deserialize)]
struct RawDetailPrevout<'a> {
    #[serde(borrow)]
    value: Option<&'a RawValue>,
}

#[doc = r" Decodes each non-coinbase input's `prevout`, bound to the transaction's inputs."]
fn spent_outputs(
    object: &serde_json::Map<String, Value>,
    transaction: &Transaction,
    raw_bytes: &[u8],
) -> Result<Option<Vec<SpentOutput>>, DecodeError> {
    let inputs = object
        .get("vin")
        .and_then(Value::as_array)
        .filter(|inputs| inputs.len() == transaction.input.len())
        .ok_or(DecodeError::InvalidField(Cause::Rejected))?;
    let raw_inputs = serde_json::from_slice::<RawDetailEnvelope<'_>>(raw_bytes)
        .map_err(|error| DecodeError::InvalidJson(Cause::from(error)))?
        .result
        .map(|detail| detail.vin)
        .ok_or(DecodeError::InvalidField(Cause::Rejected))?;
    let mut spent = Vec::with_capacity(inputs.len());
    for ((input, raw_input), decoded) in
        inputs.iter().zip(raw_inputs.iter()).zip(&transaction.input)
    {
        if decoded.previous_output.is_null() {
            continue;
        }
        let Some(prevout) = input.get("prevout").filter(|prevout| !prevout.is_null()) else {
            return Ok(None);
        };
        let raw_value = raw_input
            .prevout
            .as_ref()
            .and_then(|raw_prevout| raw_prevout.value);
        spent.push(SpentOutput {
            outpoint: decoded.previous_output,
            output: TxOut {
                value: exact_bitcoin(
                    prevout
                        .get("value")
                        .ok_or(DecodeError::InvalidField(Cause::Rejected))?,
                    raw_value,
                )?,
                script_pubkey: script_hex(
                    prevout
                        .get("scriptPubKey")
                        .and_then(|script| script.get("hex"))
                        .ok_or(DecodeError::InvalidField(Cause::Rejected))?,
                )?,
            },
        });
    }
    Ok(Some(spent))
}

#[doc = r" Parses a JSON decimal BTC amount exactly, without binary floating point."]
fn exact_bitcoin(value: &Value, raw_value: Option<&RawValue>) -> Result<Amount, DecodeError> {
    if !matches!(value, Value::Number(_)) {
        return Err(DecodeError::InvalidField(Cause::Rejected));
    }
    let text = raw_value
        .map(|raw| raw.get().trim())
        .ok_or(DecodeError::InvalidField(Cause::Rejected))?;
    Amount::from_str_in(text, Denomination::Bitcoin)
        .map_err(|error| DecodeError::InvalidField(Cause::from(error)))
}

fn script_hex(value: &Value) -> Result<ScriptBuf, DecodeError> {
    let text = value
        .as_str()
        .ok_or(DecodeError::InvalidField(Cause::Rejected))?;
    <Vec<u8> as bitcoin::hex::FromHex>::from_hex(text)
        .map(ScriptBuf::from_bytes)
        .map_err(|error| DecodeError::InvalidField(Cause::from(error)))
}
