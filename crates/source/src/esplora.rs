#![doc = r" Bounded offline Esplora decoding. All chain claims are provider observations."]
use crate::Cause;
use crate::SpentOutput;
use bitcoin::{BlockHash, Transaction, Txid, block::Header};
use serde::{Deserialize, Serialize};
mod decode;
mod endpoint;
mod request;
pub use decode::decode_response;
pub use endpoint::{EsploraEndpoint, EsploraEndpointError, MAX_ESPLORA_ENDPOINT_BYTES};
pub use request::{Request, ScriptHash, ScriptHashOrder, ScriptHashSource, script_hash_hex};

#[doc = r" Maximum number of confirmed-history entries in one Esplora script-history page."]
pub const MAX_SCRIPT_HISTORY_PAGE_ENTRIES: usize = 25;

#[doc = r" Explicit resource limits checked before parsing."]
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
    #[doc = r" Observed tip hash."]
    TipHash(BlockHash),
    #[doc = r" Observed tip height."]
    TipHeight(u32),
    #[doc = r" Observed hash at requested height."]
    BlockHash(BlockHash),
    #[doc = r" Header whose hash matches the request."]
    BlockHeader(Header),
    #[doc = r" Provider's current block status."]
    BlockStatus(BlockStatus),
    #[doc = r" At most 25 confirmed-history entries, in provider order."]
    ScriptHistory(Vec<HistoryEntry>),
    #[doc = r" Confirmed chain activity counts for one script."]
    ScriptStats {
        #[doc = r" Confirmed transaction count."]
        tx_count: u64,
    },
    #[doc = r" Full consensus transaction, preserving witness; txid matches the request."]
    Transaction(Transaction),
    #[doc = r" Provider's transaction object: status and the outputs it spends."]
    TransactionDetail(TransactionDetail),
}
#[doc = r" Independent optional block observations, never active-chain authority."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlockStatus {
    #[doc = r" Provider claims membership in its best chain."]
    pub in_best_chain: bool,
    #[doc = r" Provider's optional block height."]
    pub height: Option<u32>,
    #[doc = r" Provider's optional next best-chain block hash."]
    pub next_best: Option<BlockHash>,
}
#[doc = r" Transaction confirmation observation, never proof of inclusion or ownership."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransactionStatus {
    #[doc = r" Provider's confirmation claim."]
    pub confirmed: bool,
    #[doc = r" Optional observed height, preserved separately from confirmation."]
    pub block_height: Option<u32>,
    #[doc = r" Optional observed block hash."]
    pub block_hash: Option<BlockHash>,
    #[doc = r" Optional block timestamp in seconds."]
    pub block_time: Option<u64>,
}
#[doc = r" History discovery candidate; raw transaction must be acquired separately."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryEntry {
    #[doc = r" Provider's transaction identifier."]
    pub txid: Txid,
    #[doc = r" Provider's status at discovery time."]
    pub status: TransactionStatus,
    #[doc = r" Outputs the transaction spends, one per non-coinbase input in input order;"]
    #[doc = r" absent when the provider omitted any of them."]
    pub spent_outputs: Option<Vec<SpentOutput>>,
    #[doc = r" The row's exact original JSON bytes within the page."]
    pub original: Vec<u8>,
}
#[doc = r" A provider transaction object from `/tx/{txid}`."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransactionDetail {
    #[doc = r" Provider's current transaction status."]
    pub status: TransactionStatus,
    #[doc = r" Outputs the transaction spends, one per non-coinbase input in input order;"]
    #[doc = r" absent when the provider omitted any of them."]
    pub spent_outputs: Option<Vec<SpentOutput>>,
}
#[doc = r" Safe failures omit payload and request contents."]
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DecodeError {
    #[doc = r" Response exceeds caller byte bound."]
    #[error("Esplora response exceeds byte limit")]
    PayloadTooLarge,
    #[doc = r" Binary transaction exceeds its bound."]
    #[error("Esplora transaction exceeds byte limit")]
    TransactionTooLarge,
    #[doc = r" History exceeds the protocol page limit."]
    #[error("Esplora history exceeds {MAX_SCRIPT_HISTORY_PAGE_ENTRIES} entries")]
    HistoryTooLarge,
    #[doc = r" Malformed JSON, duplicate keys or excessive nesting."]
    #[error("invalid Esplora JSON: {0}")]
    InvalidJson(Cause),
    #[doc = r" Malformed or contradictory fields."]
    #[error("invalid Esplora response field: {0}")]
    InvalidField(Cause),
    #[doc = r" Malformed consensus serialization or trailing bytes."]
    #[error("invalid Esplora consensus bytes: {0}")]
    InvalidConsensus(Cause),
    #[doc = r" Returned content does not match requested identity."]
    #[error("Esplora response identity mismatch")]
    IdentityMismatch,
}

impl std::fmt::Debug for Response {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let kind = match self {
            Self::TipHash(_) => "TipHash",
            Self::TipHeight(_) => "TipHeight",
            Self::BlockHash(_) => "BlockHash",
            Self::BlockHeader(_) => "BlockHeader",
            Self::BlockStatus(_) => "BlockStatus",
            Self::ScriptHistory(_) => "ScriptHistory",
            Self::ScriptStats { .. } => "ScriptStats",
            Self::Transaction(_) => "Transaction",
            Self::TransactionDetail(_) => "TransactionDetail",
        };
        f.debug_struct(kind).finish_non_exhaustive()
    }
}
