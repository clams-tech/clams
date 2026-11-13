#![doc = "Decoding of Electrum responses."]
use super::request::{MAX_SCRIPT_HISTORY_ENTRIES, Request};
use super::rpc::{parse_response, take_result};
use crate::Cause;
use bitcoin::{
    Txid,
    block::Header,
    consensus::deserialize,
    hashes::{Hash, sha256},
    hex::FromHex,
};

#[doc = r" Decoded Electrum observations bound to exact caller-retained bytes."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedResponse {
    #[doc = r" Typed provider observation."]
    pub response: Response,
}

#[doc = r" Successful Electrum observations; JSON-RPC errors are not observations."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Response {
    #[doc = r" Tip header hex and height from `blockchain.headers.subscribe`."]
    TipHeader {
        #[doc = r" Provider-reported best-chain height."]
        height: u32,
        #[doc = r" Consensus header whose hash is the tip."]
        header: Header,
    },
    #[doc = r" Consensus header at the requested height."]
    BlockHeader(Header),
    #[doc = r" History entries in provider order, including mempool rows."]
    ScriptHistory(Vec<HistoryEntry>),
    #[doc = r" Electrum history fingerprint; `None` means the script has no history."]
    ScriptStatus(Option<String>),
    #[doc = r" Full consensus transaction, preserving witness."]
    Transaction(bitcoin::Transaction),
}

#[doc = r" One Electrum script-history row."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HistoryEntry {
    #[doc = r" Provider transaction identifier."]
    pub txid: Txid,
    #[doc = r" Confirmation height; `0` or negative means mempool."]
    pub height: i64,
}

impl HistoryEntry {
    #[doc = r" Confirmed history used by the wallet gap contract."]
    #[must_use]
    pub const fn confirmed(&self) -> bool {
        self.height > 0
    }
}

#[doc = r" Safe failures omit payload and request contents."]
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum DecodeError {
    #[doc = r" Response exceeds caller byte bound."]
    #[error("Electrum response exceeds byte limit")]
    PayloadTooLarge,
    #[doc = r" History exceeds the configured entry bound."]
    #[error("Electrum history exceeds entry limit")]
    HistoryTooLarge,
    #[doc = r" Malformed JSON or JSON-RPC envelope."]
    #[error("invalid Electrum JSON: {0}")]
    InvalidJson(Cause),
    #[doc = r" Malformed or contradictory fields."]
    #[error("invalid Electrum response field: {0}")]
    InvalidField(Cause),
    #[doc = r" Malformed consensus serialization."]
    #[error("invalid Electrum consensus bytes: {0}")]
    InvalidConsensus(Cause),
}

#[doc = r" Decode one retained successful Electrum JSON-RPC body for `request`."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns a typed failure when the envelope, result, or consensus payload is invalid."]
pub fn decode_response(
    request: &Request,
    bytes: &[u8],
    max_payload_bytes: usize,
) -> Result<DecodedResponse, DecodeError> {
    let object = parse_response(bytes, max_payload_bytes)?;
    let result = take_result(object)?;
    let response = match request {
        Request::HeadersSubscribe => decode_tip(&result)?,
        Request::BlockHeader { .. } => Response::BlockHeader(decode_header_hex(&result)?),
        Request::ScriptHistory { .. } => decode_history(&result)?,
        Request::ScriptSubscribe { .. } => decode_status(&result)?,
        Request::Transaction { .. } => decode_transaction(&result)?,
    };
    Ok(DecodedResponse { response })
}

fn decode_tip(value: &serde_json::Value) -> Result<Response, DecodeError> {
    let height =
        crate::native_json::u32_value(value.get("height")).map_err(DecodeError::InvalidField)?;
    let header = decode_header_hex(
        value
            .get("hex")
            .ok_or(DecodeError::InvalidField(Cause::Rejected))?,
    )?;
    Ok(Response::TipHeader { height, header })
}

fn decode_header_hex(value: &serde_json::Value) -> Result<Header, DecodeError> {
    let hex = value
        .as_str()
        .ok_or(DecodeError::InvalidField(Cause::Rejected))?;
    let bytes =
        Vec::<u8>::from_hex(hex).map_err(|error| DecodeError::InvalidField(Cause::from(error)))?;
    deserialize(&bytes).map_err(|error| DecodeError::InvalidConsensus(Cause::from(error)))
}

#[doc = r" Electrum script status: SHA256 of concatenated `{txid}:{height}:` rows, or none if empty."]
#[must_use]
pub fn history_status(entries: &[HistoryEntry]) -> Option<String> {
    if entries.is_empty() {
        return None;
    }
    let mut concat = String::new();
    for part in entries
        .iter()
        .flat_map(|entry| [entry.txid.to_string(), entry.height.to_string()])
    {
        concat.push_str(&part);
        concat.push(':');
    }
    Some(sha256::Hash::hash(concat.as_bytes()).to_string())
}

fn decode_status(value: &serde_json::Value) -> Result<Response, DecodeError> {
    if value.is_null() {
        return Ok(Response::ScriptStatus(None));
    }
    let status = value
        .as_str()
        .ok_or(DecodeError::InvalidField(Cause::Rejected))?;
    if status.len() != 64 || status.bytes().any(|byte| !byte.is_ascii_hexdigit()) {
        return Err(DecodeError::InvalidField(Cause::Rejected));
    }
    Ok(Response::ScriptStatus(Some(status.to_ascii_lowercase())))
}

fn decode_history(value: &serde_json::Value) -> Result<Response, DecodeError> {
    let rows = value
        .as_array()
        .ok_or(DecodeError::InvalidJson(Cause::Rejected))?;
    if rows.len() > MAX_SCRIPT_HISTORY_ENTRIES {
        return Err(DecodeError::HistoryTooLarge);
    }
    let mut entries = Vec::with_capacity(rows.len());
    for row in rows {
        let txid = row
            .get("tx_hash")
            .and_then(serde_json::Value::as_str)
            .ok_or(DecodeError::InvalidField(Cause::Rejected))?
            .parse()
            .map_err(|error| DecodeError::InvalidField(Cause::from(error)))?;
        let height = row
            .get("height")
            .and_then(serde_json::Value::as_i64)
            .ok_or(DecodeError::InvalidField(Cause::Rejected))?;
        entries.push(HistoryEntry { txid, height });
    }
    Ok(Response::ScriptHistory(entries))
}

fn decode_transaction(value: &serde_json::Value) -> Result<Response, DecodeError> {
    let hex = value
        .as_str()
        .ok_or(DecodeError::InvalidField(Cause::Rejected))?;
    let bytes =
        Vec::<u8>::from_hex(hex).map_err(|error| DecodeError::InvalidField(Cause::from(error)))?;
    let transaction: bitcoin::Transaction =
        deserialize(&bytes).map_err(|error| DecodeError::InvalidConsensus(Cause::from(error)))?;
    Ok(Response::Transaction(transaction))
}
