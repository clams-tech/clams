#![doc = r" Bounded offline decoding for native Liquid Electrum responses."]
#![doc = r""]
#![doc = r" This module preserves provider observations. It does not establish authentication, ownership, chain inclusion,"]
#![doc = r" active-chain status, federation state, or complete history."]

use crate::Cause;
use elements::{BlockHeader, Transaction, Txid};
use std::fmt;

mod decode;
mod request;

pub use decode::{classify_frame, decode_response};
pub use request::Request;

#[doc = r" Caller-selected limits for one native Electrum response."]
#[doc = r""]
#[doc = r" The history count is a local allocation bound; it does not describe server"]
#[doc = r" pagination or prove that the server returned complete history."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Limits {
    #[doc = r" Maximum original JSON-RPC response bytes."]
    pub max_payload_bytes: usize,
    #[doc = r" Maximum decoded transaction bytes."]
    pub max_transaction_bytes: usize,
    #[doc = r" Maximum decoded header bytes."]
    pub max_header_bytes: usize,
    #[doc = r" Maximum typed history rows retained for this response."]
    pub max_history_entries: usize,
}

#[doc = r" JSON-RPC framing fact; it does not validate a successful result."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FrameKind {
    #[doc = r" A response carrying the exact caller-selected numeric id."]
    Response,
    #[doc = r" A recognized subscription notification with no response id or result."]
    Notification,
}

#[doc = r" Safe failures for bounded Liquid Electrum decoding."]
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum DecodeError {
    #[doc = r" Response exceeds the caller's byte limit."]
    #[error("Liquid Electrum response exceeds byte limit")]
    PayloadTooLarge,
    #[doc = r" Transaction exceeds its decoded-byte limit."]
    #[error("Liquid Electrum transaction exceeds byte limit")]
    TransactionTooLarge,
    #[doc = r" Header exceeds its decoded-byte limit."]
    #[error("Liquid Electrum header exceeds byte limit")]
    HeaderTooLarge,
    #[doc = r" History exceeds the caller's entry limit."]
    #[error("Liquid Electrum history exceeds entry limit")]
    HistoryTooLarge,
    #[doc = r" JSON is malformed, duplicated, nested too deeply, or not an object."]
    #[error("invalid Liquid Electrum JSON: {0}")]
    InvalidJson(Cause),
    #[doc = r" A required field is missing or has an unsupported value."]
    #[error("invalid Liquid Electrum response field: {0}")]
    InvalidField(Cause),
    #[doc = r" Consensus bytes are malformed or contain trailing data."]
    #[error("invalid Liquid Electrum consensus bytes: {0}")]
    InvalidConsensus(Cause),
    #[doc = r" The response id is missing, malformed, or does not match the request."]
    #[error("Liquid Electrum response id mismatch")]
    ResponseIdMismatch,
    #[doc = r" A subscription notification was supplied where a response was required."]
    #[error("Liquid Electrum notification is not a response")]
    UnexpectedNotification,
    #[doc = r" A matching JSON-RPC response contains a non-null error object."]
    #[error("Liquid Electrum server returned an RPC error")]
    RpcError,
}

#[doc = r" Native provider history row; signed heights preserve the `-1` mempool value."]
#[derive(Clone, Copy, Eq, PartialEq)]
pub struct HistoryEntry {
    #[doc = r" Provider-reported Elements transaction id."]
    pub txid: Txid,
    #[doc = r" Provider-reported height (`-1`, `0`, or a positive native height)."]
    pub height: i64,
}

impl fmt::Debug for HistoryEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HistoryEntry").finish_non_exhaustive()
    }
}

#[doc = r" Decoded native response bound to the exact original JSON-RPC bytes."]
#[derive(Clone, Eq, PartialEq)]
pub struct DecodedResponse {
    #[doc = r" Typed provider observation."]
    pub response: Response,
}

impl fmt::Debug for DecodedResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DecodedResponse").finish_non_exhaustive()
    }
}

#[doc = r" Decoded provider observation; none of its variants asserts chain authority."]
#[derive(Clone, Eq, PartialEq)]
pub enum Response {
    #[doc = r" Tip subscription payload with its reported height and native header."]
    Tip {
        #[doc = r" Provider-reported tip height."]
        height: u32,
        #[doc = r" Header bytes decoded from the response."]
        header: Box<BlockHeader>,
    },
    #[doc = r" Header returned for the requested height."]
    BlockHeader(Box<BlockHeader>),
    #[doc = r" One bounded set of provider history rows."]
    ScriptHistory(Vec<HistoryEntry>),
    #[doc = r" Full native Elements transaction, including witness data."]
    Transaction(Transaction),
}

impl fmt::Debug for Response {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kind = match self {
            Self::Tip { .. } => "Tip",
            Self::BlockHeader(_) => "BlockHeader",
            Self::ScriptHistory(_) => "ScriptHistory",
            Self::Transaction(_) => "Transaction",
        };
        f.debug_struct(kind).finish_non_exhaustive()
    }
}
