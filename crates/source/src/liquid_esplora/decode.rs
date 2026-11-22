#![doc = "Decoding of Liquid Esplora responses."]
use super::{
    DecodeError, DecodedResponse, HistoryEntry, Limits, Request, Response, TransactionStatus,
};
use crate::esplora_json::{self, Fault};
use crate::liquid_consensus;
use elements::BlockHash;

#[doc = r" Decodes exact successful response bytes; the caller retains bytes and HTTP metadata."]
#[doc = r""]
#[doc = r" Native decoding establishes syntax and requested identity only. It does not"]
#[doc = r" establish ownership, value validity, inclusion, active-chain membership, or"]
#[doc = r" history completeness."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects byte/count limits, duplicate or excessively nested JSON, malformed"]
#[doc = r" fields or consensus bytes, and requested transaction/header identity mismatches."]
pub fn decode_response(
    request: &Request,
    bytes: &[u8],
    limits: Limits,
) -> Result<DecodedResponse, DecodeError> {
    if bytes.len() > limits.max_payload_bytes {
        return Err(DecodeError::PayloadTooLarge);
    }
    let response = match request {
        Request::TipHash => Response::TipHash(esplora_json::hash(bytes)?),
        Request::ScriptStats { .. } => Response::ScriptStats {
            tx_count: script_stats(&esplora_json::object(bytes)?)?,
        },
        Request::TipHeight => Response::TipHeight(esplora_json::tip_height(bytes)?),
        Request::BlockHash { .. } => Response::BlockHash(esplora_json::hash(bytes)?),
        Request::TransactionStatus { .. } => Response::TransactionStatus(transaction_status(
            &esplora_json::status(&esplora_json::object(bytes)?)?,
        )),
        Request::Transaction { .. } => {
            let tx = liquid_consensus::transaction(bytes, limits.max_transaction_bytes)
                .map_err(map_consensus_error)?;
            Response::Transaction(tx)
        }
        Request::ScriptHistory { last_seen, .. } => {
            Response::ScriptHistory(history(bytes, last_seen.as_ref())?)
        }
    };
    Ok(DecodedResponse { response })
}

const fn map_consensus_error(error: liquid_consensus::ConsensusError) -> DecodeError {
    match error {
        liquid_consensus::ConsensusError::TooLarge => DecodeError::TransactionTooLarge,
        liquid_consensus::ConsensusError::InvalidConsensus(cause) => {
            DecodeError::InvalidConsensus(cause)
        }
    }
}

impl From<Fault> for DecodeError {
    fn from(fault: Fault) -> Self {
        match fault {
            Fault::Json(cause) => Self::InvalidJson(cause),
            Fault::Field(cause) => Self::InvalidField(cause),
        }
    }
}

fn transaction_status(status: &esplora_json::Status<BlockHash>) -> TransactionStatus {
    TransactionStatus {
        confirmed: status.confirmed,
        block_height: status.block_height,
        block_hash: status.block_hash,
        block_time: status.block_time,
    }
}

fn history(
    bytes: &[u8],
    last_seen: Option<&elements::Txid>,
) -> Result<Vec<HistoryEntry>, DecodeError> {
    let rows = esplora_json::history_rows::<elements::Txid, BlockHash>(bytes, last_seen)?
        .ok_or(DecodeError::HistoryTooLarge)?;
    rows.into_iter()
        .map(|row| {
            Ok(HistoryEntry {
                txid: row.txid,
                status: transaction_status(&row.status),
                spent_outputs: super::prevout::spent_outputs(&row.value)?,
            })
        })
        .collect()
}

fn script_stats(value: &serde_json::Value) -> Result<u64, DecodeError> {
    let chain = esplora_json::required(value, "chain_stats")?;
    esplora_json::required(chain, "tx_count")?
        .as_u64()
        .ok_or(DecodeError::InvalidField(crate::Cause::Rejected))
}
