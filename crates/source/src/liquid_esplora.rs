#![doc = r" Bounded offline Liquid Esplora decoding."]
#![doc = r""]
#![doc = r" All chain and confirmation claims remain provider observations. Consensus"]
#![doc = r" decoding establishes only syntax and the requested native identity."]

use crate::Cause;
use elements::{BlockHash, Transaction, Txid};
use serde::{Deserialize, Serialize};

mod decode;
mod prevout;
mod request;

pub use crate::esplora::MAX_SCRIPT_HISTORY_PAGE_ENTRIES;
pub use decode::decode_response;
pub use prevout::LiquidSpentOutput;
pub use request::{Request, ScriptHash};

#[doc = r" Explicit resource limits checked before parsing or binary allocation."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    #[doc = r" Maximum original response size."]
    pub max_payload_bytes: usize,
    #[doc = r" Maximum binary transaction size."]
    pub max_transaction_bytes: usize,
}

#[doc = r" Decoded observations bound to exact caller-retained bytes."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedResponse {
    #[doc = r" Typed provider observation."]
    pub response: Response,
}

#[doc = r" Successful response observations; absence never retracts earlier evidence."]
#[derive(Clone, PartialEq, Eq)]
pub enum Response {
    #[doc = r" Observed Liquid tip block hash."]
    TipHash(BlockHash),
    #[doc = r" Observed Liquid tip height."]
    TipHeight(u32),
    #[doc = r" Observed Liquid hash at the requested height."]
    BlockHash(BlockHash),
    #[doc = r" At most 25 confirmed-history entries, in provider order."]
    ScriptHistory(Vec<HistoryEntry>),
    #[doc = r" Confirmed transaction count of one script."]
    ScriptStats {
        #[doc = r" Confirmed transaction count."]
        tx_count: u64,
    },
    #[doc = "Confirmation observation for a selected transaction."]
    TransactionStatus(TransactionStatus),
    #[doc = r" Full native Elements transaction, preserving witness."]
    Transaction(Transaction),
}

#[doc = r" Transaction confirmation observation, never proof of inclusion or ownership."]
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransactionStatus {
    #[doc = r" Provider's confirmation claim."]
    pub confirmed: bool,
    #[doc = r" Optional observed height, preserved separately from confirmation."]
    pub block_height: Option<u32>,
    #[doc = r" Optional observed Liquid block hash."]
    pub block_hash: Option<BlockHash>,
    #[doc = r" Optional block timestamp in seconds."]
    pub block_time: Option<u64>,
}

#[doc = r" History discovery candidate; raw transaction must be acquired separately."]
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryEntry {
    #[doc = r" Provider's native Elements transaction identifier."]
    pub txid: Txid,
    #[doc = r" Provider's status at discovery time."]
    pub status: TransactionStatus,
    #[doc = r" Outputs the transaction's ordinary inputs spend, in input order, as the"]
    #[doc = r" row reports them; absent when the row omits any of them."]
    pub spent_outputs: Option<Vec<LiquidSpentOutput>>,
}

#[doc = r" Safe failures omit payload and request contents."]
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DecodeError {
    #[doc = r" Response exceeds the caller byte bound."]
    #[error("Liquid Esplora response exceeds byte limit")]
    PayloadTooLarge,
    #[doc = r" Binary transaction exceeds its caller bound."]
    #[error("Liquid Esplora transaction exceeds byte limit")]
    TransactionTooLarge,
    #[doc = r" History exceeds the protocol page limit."]
    #[error("Liquid Esplora history exceeds {MAX_SCRIPT_HISTORY_PAGE_ENTRIES} entries")]
    HistoryTooLarge,
    #[doc = r" Malformed JSON, duplicate keys or excessive nesting."]
    #[error("invalid Liquid Esplora JSON: {0}")]
    InvalidJson(Cause),
    #[doc = r" Malformed or contradictory response fields."]
    #[error("invalid Liquid Esplora response field: {0}")]
    InvalidField(Cause),
    #[doc = r" Malformed consensus serialization or trailing bytes."]
    #[error("invalid Liquid Esplora consensus bytes: {0}")]
    InvalidConsensus(Cause),
    #[doc = r" Returned content does not match the requested native identity."]
    #[error("Liquid Esplora response identity mismatch")]
    IdentityMismatch,
}

impl std::fmt::Debug for Response {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let kind = match self {
            Self::TipHash(_) => "TipHash",
            Self::TipHeight(_) => "TipHeight",
            Self::ScriptStats { .. } => "ScriptStats",
            Self::BlockHash(_) => "BlockHash",
            Self::ScriptHistory(_) => "ScriptHistory",
            Self::TransactionStatus(_) => "TransactionStatus",
            Self::Transaction(_) => "Transaction",
        };
        f.debug_struct(kind).finish_non_exhaustive()
    }
}
