#![doc = "Decoding of Esplora HTTP responses."]
use super::{
    BlockStatus, DecodeError, DecodedResponse, HistoryEntry, Limits, Request, Response,
    TransactionDetail, TransactionStatus,
};
use crate::Cause;
use crate::SpentOutput;
use crate::esplora_json::{self, Fault};
use bitcoin::{
    Amount, BlockHash, OutPoint, ScriptBuf, TxOut, Txid, block::Header, consensus::deserialize,
    hex::FromHex,
};
use serde_json::Value;

#[doc = r" Decodes exact successful response bytes; the caller retains bytes and HTTP metadata."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects byte/count limits, duplicate JSON keys, malformed fields or consensus"]
#[doc = r" bytes, and requested transaction/header identity mismatches. This establishes"]
#[doc = r" no ownership, complete enumeration, transaction inclusion or active chain."]
pub fn decode_response(
    request: &Request,
    bytes: &[u8],
    limits: Limits,
) -> Result<DecodedResponse, DecodeError> {
    validate_response_bounds(request, bytes, limits)?;
    let response = decode_typed_response(request, bytes)?;
    Ok(DecodedResponse { response })
}

impl From<Fault> for DecodeError {
    fn from(fault: Fault) -> Self {
        match fault {
            Fault::Json(cause) => Self::InvalidJson(cause),
            Fault::Field(cause) => Self::InvalidField(cause),
        }
    }
}

fn validate_response_bounds(
    request: &Request,
    bytes: &[u8],
    limits: Limits,
) -> Result<(), DecodeError> {
    if bytes.len() > limits.max_payload_bytes {
        return Err(DecodeError::PayloadTooLarge);
    }
    if matches!(request, Request::Transaction { .. }) && bytes.len() > limits.max_transaction_bytes
    {
        return Err(DecodeError::TransactionTooLarge);
    }
    Ok(())
}

fn decode_typed_response(request: &Request, bytes: &[u8]) -> Result<Response, DecodeError> {
    Ok(match request {
        Request::TipHash => Response::TipHash(esplora_json::hash(bytes)?),
        Request::TipHeight => Response::TipHeight(esplora_json::tip_height(bytes)?),
        Request::BlockHash { .. } => Response::BlockHash(esplora_json::hash(bytes)?),
        Request::BlockHeader { .. } => Response::BlockHeader(decode_block_header(bytes)?),
        Request::Transaction { .. } => Response::Transaction(decode_transaction(bytes)?),
        Request::BlockStatus { .. } => {
            let status = esplora_json::block_status(&esplora_json::object(bytes)?)?;
            Response::BlockStatus(BlockStatus {
                in_best_chain: status.in_best_chain,
                height: status.height,
                next_best: status.next_best,
            })
        }
        Request::ScriptStats { .. } => Response::ScriptStats {
            tx_count: script_stats(&esplora_json::object(bytes)?)?,
        },
        Request::ScriptHistory { last_seen, .. } => {
            Response::ScriptHistory(decode_script_history(bytes, last_seen.as_ref())?)
        }
        Request::TransactionDetail { txid } => {
            Response::TransactionDetail(transaction_detail(bytes, txid)?)
        }
    })
}

fn transaction_status(status: &esplora_json::Status<BlockHash>) -> TransactionStatus {
    TransactionStatus {
        confirmed: status.confirmed,
        block_height: status.block_height,
        block_hash: status.block_hash,
        block_time: status.block_time,
    }
}

fn script_stats(value: &Value) -> Result<u64, DecodeError> {
    let chain = esplora_json::required(value, "chain_stats")?;
    esplora_json::required(chain, "tx_count")?
        .as_u64()
        .ok_or(DecodeError::InvalidField(Cause::Rejected))
}

fn decode_block_header(bytes: &[u8]) -> Result<Header, DecodeError> {
    let text = std::str::from_utf8(bytes)
        .map_err(|error| DecodeError::InvalidConsensus(Cause::from(error)))?;
    if text.len() != 160 {
        return Err(DecodeError::InvalidConsensus(Cause::Rejected));
    }
    let consensus_bytes =
        Vec::from_hex(text).map_err(|error| DecodeError::InvalidConsensus(Cause::from(error)))?;
    deserialize(&consensus_bytes).map_err(|error| DecodeError::InvalidConsensus(Cause::from(error)))
}

fn decode_transaction(bytes: &[u8]) -> Result<bitcoin::Transaction, DecodeError> {
    deserialize(bytes).map_err(|error| DecodeError::InvalidConsensus(Cause::from(error)))
}

fn decode_script_history(
    bytes: &[u8],
    last_seen: Option<&Txid>,
) -> Result<Vec<HistoryEntry>, DecodeError> {
    let rows = esplora_json::history_rows::<Txid, BlockHash>(bytes, last_seen)?
        .ok_or(DecodeError::HistoryTooLarge)?;
    rows.into_iter()
        .map(|row| {
            Ok(HistoryEntry {
                txid: row.txid,
                status: transaction_status(&row.status),
                spent_outputs: spent_outputs(&row.value)?,
                original: row.original,
            })
        })
        .collect()
}

fn transaction_detail(bytes: &[u8], txid: &Txid) -> Result<TransactionDetail, DecodeError> {
    let value = esplora_json::object(bytes)?;
    let named = esplora_json::required(&value, "txid")?
        .as_str()
        .ok_or(DecodeError::InvalidField(Cause::Rejected))?
        .parse::<Txid>()
        .map_err(|error| DecodeError::InvalidField(Cause::from(error)))?;
    if named != *txid {
        return Err(DecodeError::IdentityMismatch);
    }
    Ok(TransactionDetail {
        status: transaction_status(&esplora_json::status(esplora_json::required(
            &value, "status",
        )?)?),
        spent_outputs: spent_outputs(&value)?,
    })
}

fn spent_outputs(transaction: &Value) -> Result<Option<Vec<SpentOutput>>, DecodeError> {
    let Some(prevouts) = esplora_json::prevouts::<Txid>(transaction)? else {
        return Ok(None);
    };
    prevouts
        .into_iter()
        .map(|prevout| {
            let value = esplora_json::explicit_value(prevout.output)?
                .ok_or(DecodeError::InvalidField(Cause::Rejected))?;
            Ok(SpentOutput {
                outpoint: OutPoint::new(prevout.txid, prevout.vout),
                output: TxOut {
                    value: Amount::from_sat(value),
                    script_pubkey: ScriptBuf::from_bytes(esplora_json::script_pubkey(
                        prevout.output,
                    )?),
                },
            })
        })
        .collect::<Result<Vec<_>, DecodeError>>()
        .map(Some)
}
