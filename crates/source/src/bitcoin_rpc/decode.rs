#![doc = "Decoding of Bitcoin Core RPC responses."]
use super::request::Request;
use crate::Cause;
use bitcoin::{
    BlockHash,
    block::{Block, Header},
    consensus::deserialize,
    hex::FromHex,
};
use serde_json::Value;

mod verbose;
pub use verbose::{TransactionBlock, TransactionDetail};

#[doc = r" Maximum bytes for transient Bitcoin Core RPC responses that are decoded but"]
#[doc = r" never retained as evidence (full blocks, raw transactions). Mainnet blocks"]
#[doc = r" since ~2013 are 1–4 MB (2–8 MB as JSON hex); the standard"]
#[doc = r" `max_response_bytes` (~752 KB) would reject them. This larger bound is"]
#[doc = r" only used for transient decode paths."]
pub const MAX_TRANSIENT_RESPONSE_BYTES: usize = 16 * 1024 * 1024;

#[doc = r" Decoded Bitcoin Core observations bound to exact caller-retained bytes."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedResponse {
    #[doc = r" Typed provider observation."]
    pub response: Response,
}

#[doc = r" Successful Bitcoin Core observations; JSON-RPC errors are not observations."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Response {
    #[doc = r" Hash at a requested height."]
    BlockHash(BlockHash),
    #[doc = r" Consensus header whose hash matches the request."]
    BlockHeader(Header),
    #[doc = r" Provider-reported height for a header hash."]
    BlockHeaderInfo {
        #[doc = r" Header hash."]
        hash: BlockHash,
        #[doc = r" Provider-reported height."]
        height: u32,
    },
    #[doc = r" Filter-scan result for one explicit script set and height range."]
    ScanBlocks(ScanBlocks),
    #[doc = r" Full consensus block, including witness."]
    Block(Block),
    #[doc = r" Full consensus transaction, including witness."]
    Transaction(bitcoin::Transaction),
    #[doc = r" Provider chain and best-chain tip."]
    BlockchainInfo {
        #[doc = r" Provider-reported best-chain height."]
        height: u32,
        #[doc = r" Provider-reported best-chain tip hash."]
        best_block_hash: BlockHash,
    },
    #[doc = r" Basic block-filter index readiness, absent when the node has no such index."]
    BlockFilterIndex(Option<BlockFilterIndex>),
    #[doc = r" Transaction with its containing block, when confirmed."]
    TransactionDetail(TransactionDetail),
}

#[doc = r" Basic block-filter index synchronization state reported by Bitcoin Core."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockFilterIndex {
    #[doc = r" Whether the index has finished processing its indexed chain."]
    pub synced: bool,
    #[doc = r" Highest block height available in the index."]
    pub best_block_height: u32,
}

#[doc = r" `scanblocks` result; `completed` is required before the hashes are used."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScanBlocks {
    #[doc = r" Inclusive start height the provider claims it scanned."]
    pub from_height: u32,
    #[doc = r" Inclusive stop height the provider claims it scanned."]
    pub to_height: u32,
    #[doc = r" Block hashes whose basic filters matched the requested scripts."]
    pub relevant_blocks: Vec<BlockHash>,
    #[doc = r" Whether the provider finished the requested range."]
    pub completed: bool,
}

#[doc = r" Safe failures omit payload and request contents."]
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum DecodeError {
    #[doc = r" Response exceeds caller byte bound."]
    #[error("Bitcoin Core RPC response exceeds byte limit")]
    PayloadTooLarge,
    #[doc = r" Malformed JSON or JSON-RPC envelope."]
    #[error("invalid Bitcoin Core RPC JSON: {0}")]
    InvalidJson(Cause),
    #[doc = r" Malformed or contradictory fields."]
    #[error("invalid Bitcoin Core RPC response field: {0}")]
    InvalidField(Cause),
    #[doc = r" JSON-RPC error object was present."]
    #[error("Bitcoin Core RPC returned an error")]
    RpcError,
    #[doc = r" Malformed consensus serialization."]
    #[error("invalid Bitcoin Core RPC consensus bytes: {0}")]
    InvalidConsensus(Cause),
    #[doc = r" Returned content does not match the request."]
    #[error("Bitcoin Core RPC response identity mismatch: {0}")]
    IdentityMismatch(Cause),
}

#[doc = r" Decode one retained successful Bitcoin Core JSON-RPC body for `request`."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects oversized bodies, malformed JSON-RPC envelopes, RPC errors, invalid"]
#[doc = r" consensus bytes, and identity mismatches."]
pub fn decode_response(
    request: &Request,
    bytes: &[u8],
    max_payload_bytes: usize,
) -> Result<DecodedResponse, DecodeError> {
    if bytes.len() > max_payload_bytes {
        return Err(DecodeError::PayloadTooLarge);
    }
    let object = crate::native_json::object(bytes).map_err(DecodeError::InvalidJson)?;
    if object.get("error").is_some_and(|error| !error.is_null()) {
        return Err(DecodeError::RpcError);
    }
    let result = object
        .get("result")
        .ok_or(DecodeError::InvalidJson(Cause::Rejected))?;
    let response = decode_result(request, result, bytes)?;
    Ok(DecodedResponse { response })
}

fn decode_result(request: &Request, result: &Value, bytes: &[u8]) -> Result<Response, DecodeError> {
    Ok(match request {
        Request::GetBlockHash { .. } => Response::BlockHash(hash(result)?),
        Request::GetBlockHeader { .. } => Response::BlockHeader(expected_header(result)?),
        Request::GetBlockHeaderInfo { .. } => {
            let (hash, height) = header_info(result)?;
            Response::BlockHeaderInfo { hash, height }
        }
        Request::ScanBlocks {
            start_height,
            stop_height,
            ..
        } => Response::ScanBlocks(scan_blocks(result, *start_height, *stop_height)?),
        Request::GetBlock { .. } => Response::Block(expected_block(result)?),
        Request::GetBlockVerbose { .. } => return Err(DecodeError::InvalidField(Cause::Rejected)),
        Request::GetRawTransaction { .. } => Response::Transaction(expected_transaction(result)?),
        Request::GetBlockchainInfo => verbose::blockchain_info(result)?,
        Request::GetBlockFilterIndexInfo => Response::BlockFilterIndex(block_filter_index(result)?),
        Request::GetTransactionDetail { .. } => {
            Response::TransactionDetail(verbose::transaction_detail(result, bytes)?)
        }
    })
}

fn block_filter_index(value: &Value) -> Result<Option<BlockFilterIndex>, DecodeError> {
    let object = value
        .as_object()
        .ok_or(DecodeError::InvalidField(Cause::Rejected))?;
    let Some(index) = object.get("basic block filter index") else {
        return Ok(None);
    };
    let index = index
        .as_object()
        .ok_or(DecodeError::InvalidField(Cause::Rejected))?;
    let synced = index
        .get("synced")
        .and_then(Value::as_bool)
        .ok_or(DecodeError::InvalidField(Cause::Rejected))?;
    let best_block_height = u32_field(index, "best_block_height")?;
    Ok(Some(BlockFilterIndex {
        synced,
        best_block_height,
    }))
}

fn expected_header(value: &Value) -> Result<Header, DecodeError> {
    header_hex(value)
}

fn expected_block(value: &Value) -> Result<Block, DecodeError> {
    block_hex(value)
}

pub(super) fn expected_transaction(value: &Value) -> Result<bitcoin::Transaction, DecodeError> {
    transaction_hex(value)
}

pub(super) fn hash(value: &Value) -> Result<BlockHash, DecodeError> {
    let text = value
        .as_str()
        .ok_or(DecodeError::InvalidField(Cause::Rejected))?;
    text.parse()
        .map_err(|error| DecodeError::InvalidField(Cause::from(error)))
}

fn header_hex(value: &Value) -> Result<Header, DecodeError> {
    let consensus_bytes = hex_bytes(value)?;
    deserialize(&consensus_bytes).map_err(|error| DecodeError::InvalidConsensus(Cause::from(error)))
}

fn block_hex(value: &Value) -> Result<Block, DecodeError> {
    let consensus_bytes = hex_bytes(value)?;
    deserialize(&consensus_bytes).map_err(|error| DecodeError::InvalidConsensus(Cause::from(error)))
}

fn transaction_hex(value: &Value) -> Result<bitcoin::Transaction, DecodeError> {
    let consensus_bytes = hex_bytes(value)?;
    deserialize(&consensus_bytes).map_err(|error| DecodeError::InvalidConsensus(Cause::from(error)))
}

fn header_info(value: &Value) -> Result<(BlockHash, u32), DecodeError> {
    let object = value
        .as_object()
        .ok_or(DecodeError::InvalidField(Cause::Rejected))?;
    let hash = hash(
        object
            .get("hash")
            .ok_or(DecodeError::InvalidField(Cause::Rejected))?,
    )?;
    let height = u32_field(object, "height")?;
    Ok((hash, height))
}

fn hex_bytes(value: &Value) -> Result<Vec<u8>, DecodeError> {
    let text = value
        .as_str()
        .ok_or(DecodeError::InvalidField(Cause::Rejected))?;
    Vec::from_hex(text).map_err(|error| DecodeError::InvalidConsensus(Cause::from(error)))
}

fn scan_blocks(
    value: &Value,
    start_height: u32,
    stop_height: u32,
) -> Result<ScanBlocks, DecodeError> {
    let object = value
        .as_object()
        .ok_or(DecodeError::InvalidField(Cause::Rejected))?;
    let from_height = u32_field(object, "from_height")?;
    let to_height = u32_field(object, "to_height")?;
    let completed = object
        .get("completed")
        .and_then(Value::as_bool)
        .ok_or(DecodeError::InvalidField(Cause::Rejected))?;
    if from_height != start_height || to_height != stop_height {
        return Err(DecodeError::IdentityMismatch(Cause::Rejected));
    }
    let blocks = object
        .get("relevant_blocks")
        .and_then(Value::as_array)
        .ok_or(DecodeError::InvalidField(Cause::Rejected))?;
    let mut relevant_blocks = Vec::with_capacity(blocks.len());
    for item in blocks {
        relevant_blocks.push(hash(item)?);
    }
    Ok(ScanBlocks {
        from_height,
        to_height,
        relevant_blocks,
        completed,
    })
}

pub(super) fn u32_field(
    object: &serde_json::Map<String, Value>,
    key: &str,
) -> Result<u32, DecodeError> {
    let value = object
        .get(key)
        .and_then(Value::as_u64)
        .ok_or(DecodeError::InvalidField(Cause::Rejected))?;
    u32::try_from(value).map_err(|error| DecodeError::InvalidField(Cause::from(error)))
}
