#![doc = r" Retained native CLN coin movements; decoding does not infer accounting purpose."]
mod decode;
use crate::Cause;
use bitcoin::{OutPoint, Txid, hashes::sha256, secp256k1::PublicKey};
pub use decode::decode_cln_movement_record;
pub(crate) use decode::decode_fields;
use serde::{Deserialize, Serialize};

#[doc = r" Maximum bytes in a native account or tag."]
pub const MAX_MOVEMENT_STRING_BYTES: usize = 256;
#[doc = r" Maximum additional tags retained per record."]
pub const MAX_MOVEMENT_EXTRA_TAGS: usize = 32;
#[doc = r" RPC collection selected by the caller, separately from untrusted record fields."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MovementKind {
    #[doc = r" `listchannelmoves.channelmoves[]`."]
    Channel,
    #[doc = r" `listchainmoves.chainmoves[]`."]
    Chain,
}
#[doc = r" Native account identity, without ownership inference."]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind", content = "value")]
pub enum MovementAccount {
    #[doc = r" Channel identifier, not a funding transaction id."]
    Channel(sha256::Hash),
    #[doc = r" Node wallet."]
    Wallet,
    #[doc = r" Native external account."]
    External,
    #[doc = r" Bounded unrecognized account for later review."]
    Unknown(String),
}
#[doc = r" Immutable validated native facts."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NativeMovementRecord {
    kind: MovementKind,
    created_index: u64,
    account: MovementAccount,
    credit_msat: u64,
    debit_msat: u64,
    timestamp: u64,
    primary_tag: String,
    extra_tags: Vec<String>,
    fees_msat: Option<u64>,
    payment_hash: Option<sha256::Hash>,
    group_id: Option<u64>,
    part_id: Option<u64>,
    chain: Option<NativeChainMovement>,
}
impl NativeMovementRecord {
    #[doc = r" Selected native collection."]
    #[must_use]
    pub const fn kind(&self) -> MovementKind {
        self.kind
    }
    #[doc = r" Nonzero native index within the selected collection."]
    #[must_use]
    pub const fn created_index(&self) -> u64 {
        self.created_index
    }
    #[doc = r" Native account."]
    #[must_use]
    pub const fn account(&self) -> &MovementAccount {
        &self.account
    }
    #[doc = r" Exact credit in millisatoshis."]
    #[must_use]
    pub const fn credit_msat(&self) -> u64 {
        self.credit_msat
    }
    #[doc = r" Exact debit in millisatoshis."]
    #[must_use]
    pub const fn debit_msat(&self) -> u64 {
        self.debit_msat
    }
    #[doc = r" Native Unix timestamp in seconds."]
    #[must_use]
    pub const fn timestamp(&self) -> u64 {
        self.timestamp
    }
    #[doc = r" Native tag, including unsupported values."]
    #[must_use]
    pub fn primary_tag(&self) -> &str {
        &self.primary_tag
    }
    #[doc = r" Native extra tags; empty for a channel record without this extension."]
    #[must_use]
    pub fn extra_tags(&self) -> &[String] {
        &self.extra_tags
    }
    #[doc = r" Native fee assertion; absence differs from zero."]
    #[must_use]
    pub const fn fees_msat(&self) -> Option<u64> {
        self.fees_msat
    }
    #[doc = r" Optional payment hash; not a unique movement identity."]
    #[must_use]
    pub const fn payment_hash(&self) -> Option<sha256::Hash> {
        self.payment_hash
    }
    #[doc = r" Optional native payment group."]
    #[must_use]
    pub const fn group_id(&self) -> Option<u64> {
        self.group_id
    }
    #[doc = r" Optional native payment part."]
    #[must_use]
    pub const fn part_id(&self) -> Option<u64> {
        self.part_id
    }
    #[doc = r" Required chain details for a chain movement."]
    #[must_use]
    pub const fn chain(&self) -> Option<&NativeChainMovement> {
        self.chain.as_ref()
    }
}
#[doc = r" Immutable validated native facts."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NativeChainMovement {
    utxo: OutPoint,
    output_msat: u64,
    spending_txid: Option<Txid>,
    blockheight: u32,
    originating_account: Option<MovementAccount>,
    output_count: Option<u32>,
    peer_id: Option<PublicKey>,
}
impl NativeChainMovement {
    #[doc = r" Native created or spent outpoint."]
    #[must_use]
    pub const fn utxo(&self) -> OutPoint {
        self.utxo
    }
    #[doc = r" Full output amount, always divisible by 1000; not ownership."]
    #[must_use]
    pub const fn output_msat(&self) -> u64 {
        self.output_msat
    }
    #[doc = r" Optional transaction spending the outpoint."]
    #[must_use]
    pub const fn spending_txid(&self) -> Option<Txid> {
        self.spending_txid
    }
    #[doc = r" Historical reported height, not current active-chain confirmation."]
    #[doc = r" Zero may describe a proposal or unconfirmed event; positive heights may be stale after a reorg."]
    #[must_use]
    pub const fn blockheight(&self) -> u32 {
        self.blockheight
    }
    #[doc = r" Optional originating account."]
    #[must_use]
    pub const fn originating_account(&self) -> Option<&MovementAccount> {
        self.originating_account.as_ref()
    }
    #[doc = r" Optional native transaction output count."]
    #[must_use]
    pub const fn output_count(&self) -> Option<u32> {
        self.output_count
    }
    #[doc = r" Optional compressed peer public key."]
    #[must_use]
    pub const fn peer_id(&self) -> Option<PublicKey> {
        self.peer_id
    }
}
#[doc = r" Invalid retained payload or native field."]
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MovementDecodeError {
    #[doc = r" Caller byte bound exceeded."]
    #[error("movement payload exceeds byte limit")]
    PayloadTooLarge,
    #[doc = r" JSON is required."]
    #[error("movement decoder requires JSON")]
    UnsupportedEncoding,
    #[doc = r" Invalid object, duplicate key, or excessive nesting."]
    #[error("invalid native movement JSON: {0}")]
    InvalidJson(Cause),
    #[doc = r" Missing required native field."]
    #[error("missing native movement field: {0}")]
    MissingField(&'static str),
    #[doc = r" Malformed, contradictory, or over-limit field."]
    #[error("invalid native movement field: {0}: {1}")]
    InvalidField(&'static str, Cause),
}
