#![doc = r" Bounded offline Core Lightning REST decoding with exact record byte slices."]
#![doc = r""]
#![doc = r" Callers retain the full request, HTTP status, and original response before"]
#![doc = r" decoding. Settlement pages traverse positive update indexes; native movement"]
#![doc = r" pages traverse independent positive creation indexes. Neither a short page"]
#![doc = r" nor an empty page proves complete financial history."]

use crate::Cause;
use bitcoin::{Network, secp256k1::PublicKey};
use std::fmt;

mod decode;
mod fund_output;
mod import;
mod page;
mod peer_channels;
mod request;
mod snapshot;
mod snapshot_request;
pub use fund_output::{FundOutput, decode_fund_output};
pub use import::{
    ClnImportDataset, ClnImportIndexed, ClnImportOutpoint, ClnImportRecords, ClnImportTransaction,
    MAX_IMPORT_RECORDS as MAX_CLN_IMPORT_RECORDS, decode_import_dataset,
};
pub use snapshot::{HistoryRecord, HistorySnapshot};
pub use snapshot_request::SnapshotRequest;

pub use decode::decode_response;
pub use request::{
    CreatedIndex, CreatedPageRequest, IndexedPageRequest, PeerChannelsRequest, Request,
    RequestError, UpdatedIndex, UpdatedPageRequest,
};

#[doc = r" Maximum exact response body accepted from a node."]
pub const MAX_RESPONSE_BYTES: usize = 16_000_000;
#[doc = r" Maximum rows accepted from one whole-state snapshot answer."]
pub const MAX_SNAPSHOT_RECORDS: u32 = 1_000_000;
#[doc = r" Maximum records covered by one bounded page and downstream ingest transaction."]
pub const MAX_PAGE_RECORDS: u16 = 1000;

#[doc = r" Native schema identity shared by durable fetch and source preparation."]
#[doc = r" Compatible node patch versions remain separate retained `getinfo` evidence."]
#[must_use]
pub fn source_version() -> crate::SourceVersion {
    crate::SourceVersion {
        protocol: crate::SourceProtocol::Cln,
        api: "cln-rest-history-v1".into(),
        record: 1,
    }
}

#[doc = r" Current source-owned normalization dependencies for the live history profiles."]
#[must_use]
pub const fn normalization_version() -> crate::NormalizationVersion {
    crate::NormalizationVersion {
        decoder: crate::CURRENT_DECODER_VERSION,
        schema: 1,
        policy: 1,
        ownership: 1,
    }
}

#[doc = r" Explicit response byte bound, checked before parsing or hashing."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    max_payload_bytes: usize,
}

impl Limits {
    #[doc = r" Constructs a byte limit within the public maximum."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects zero or a limit exceeding [`MAX_RESPONSE_BYTES`]."]
    pub const fn new(max_payload_bytes: usize) -> Result<Self, DecodeError> {
        if max_payload_bytes == 0 || max_payload_bytes > MAX_RESPONSE_BYTES {
            return Err(DecodeError::InvalidLimits);
        }
        Ok(Self { max_payload_bytes })
    }
}

#[doc = r" Observations bound to the whole original response, including unknown fields."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedResponse<'a> {
    #[doc = r" Request-specific observations, with borrowed original record bytes."]
    pub response: Response<'a>,
}

#[doc = r" Successful native response; none of these observations establishes ownership."]
#[derive(Clone, PartialEq, Eq)]
pub enum Response<'a> {
    #[doc = r" Node identity and network to crosscheck against explicit configuration."]
    GetInfo(NodeInfo),
    #[doc = r" Native channel-account movements in created-index order."]
    ChannelMoves(CreatedPage<'a>),
    #[doc = r" Native chain-account movements in created-index order."]
    ChainMoves(CreatedPage<'a>),
    #[doc = r" Current peer-channel rows, identified by exact funding outpoint."]
    PeerChannels(PeerChannelsSnapshot<'a>),
    #[doc = r" Wallet outputs, including spent outputs; no ownership or spendability is inferred."]
    Funds(HistorySnapshot<'a>),
    #[doc = r" Full native transaction records with checked consensus transaction identity."]
    Transactions(HistorySnapshot<'a>),
    #[doc = r" Historical closed-channel records with exact funding outpoints."]
    ClosedChannels(HistorySnapshot<'a>),
    #[doc = r" Changed invoices; individual semantics require native normalization."]
    Invoices(UpdatedPage<'a>),
    #[doc = r" Changed settled forwards; individual semantics require normalization."]
    Forwards(UpdatedPage<'a>),
    #[doc = r" Changed outgoing send attempts; complete rows are individual parts."]
    SendPays(UpdatedPage<'a>),
}

#[doc = r" Current peer-channel rows from one bounded unfiltered response."]
#[derive(Clone, PartialEq, Eq)]
pub struct PeerChannelsSnapshot<'a> {
    records: Vec<PeerChannelRecord<'a>>,
}

impl<'a> PeerChannelsSnapshot<'a> {
    #[doc = r" Exact channel rows in provider response order."]
    #[must_use]
    pub fn records(&self) -> &[PeerChannelRecord<'a>] {
        &self.records
    }
}

#[doc = r" One exact native peer-channel row and its canonical funding identity."]
#[derive(Clone, PartialEq, Eq)]
pub struct PeerChannelRecord<'a> {
    original: &'a [u8],
    outpoint: bitcoin::OutPoint,
}

impl<'a> PeerChannelRecord<'a> {
    #[doc = r" Borrows the exact row bytes from the retained response body."]
    #[must_use]
    pub const fn original(&self) -> &'a [u8] {
        self.original
    }

    #[doc = r" Returns the exact canonical funding outpoint."]
    #[must_use]
    pub const fn outpoint(&self) -> bitcoin::OutPoint {
        self.outpoint
    }
}

#[doc = r" A fully checked page in one positive native index domain."]
#[derive(Clone, PartialEq, Eq)]
pub struct IndexedPage<Record> {
    pub(super) records: Vec<Record>,
    pub(super) next_start: u64,
    pub(super) fills_limit: bool,
}

#[doc = r" A fully checked page in the positive native created-index domain."]
pub type CreatedPage<'a> = IndexedPage<CreatedPageRecord<'a>>;

#[doc = r" A fully checked page in the positive native updated-index domain."]
pub type UpdatedPage<'a> = IndexedPage<PageRecord<'a>>;

impl<Record> IndexedPage<Record> {
    #[doc = r" Exact source object slices in strictly increasing index order."]
    #[must_use]
    pub fn records(&self) -> &[Record] {
        &self.records
    }

    #[doc = r" Inclusive start for a later page, or the unchanged start for an empty page."]
    #[doc = r""]
    #[doc = r" This is a native index, separate from any local storage revision. Persist"]
    #[doc = r" it only atomically with all records in this page. No cursor is returned"]
    #[doc = r" when the final index cannot be incremented without overflow."]
    #[must_use]
    pub const fn next_start(&self) -> u64 {
        self.next_start
    }

    #[doc = r" Whether this response filled its requested record limit."]
    #[doc = r""]
    #[doc = r" A full page requires another request to determine whether more records"]
    #[doc = r" are visible; a short page still establishes no history completeness."]
    #[must_use]
    pub const fn fills_limit(&self) -> bool {
        self.fills_limit
    }
}

impl<Record> fmt::Debug for IndexedPage<Record> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("IndexedPage([redacted])")
    }
}

#[doc = r" One exact original movement object and its positive source identity."]
#[derive(Clone, PartialEq, Eq)]
pub struct CreatedPageRecord<'a> {
    pub(super) original: &'a [u8],
    pub(super) created_index: u64,
}

impl<'a> CreatedPageRecord<'a> {
    #[doc = r" Borrows exact object bytes, preserving whitespace and JSON spelling."]
    #[must_use]
    pub const fn original(&self) -> &'a [u8] {
        self.original
    }

    #[doc = r" Positive native movement identity within its selected collection."]
    #[must_use]
    pub const fn created_index(&self) -> u64 {
        self.created_index
    }
}
impl fmt::Debug for CreatedPageRecord<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("CreatedPageRecord([redacted])")
    }
}

#[doc = r" Node assertions; the caller must verify identity and network before ingestion."]
#[derive(Clone, PartialEq, Eq)]
pub struct NodeInfo {
    #[doc = r" Valid compressed secp256k1 node public key; never economic-owner evidence."]
    pub id: PublicKey,
    #[doc = r" Explicit native network assertion."]
    pub network: Network,
    #[doc = r" Bounded native software version, separate from the decoder contract."]
    pub version: String,
    #[doc = r" Node-reported active-chain tip height, when present; never block evidence."]
    pub blockheight: Option<u32>,
}
impl fmt::Debug for NodeInfo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("NodeInfo([redacted])")
    }
}

#[doc = r" One exact original object, with its source-native traversal position."]
#[derive(Clone, PartialEq, Eq)]
pub struct PageRecord<'a> {
    pub(super) original: &'a [u8],
    pub(super) created_index: u64,
    pub(super) updated_index: u64,
}

impl<'a> PageRecord<'a> {
    #[doc = r" Borrows the exact object bytes, preserving whitespace and JSON spelling."]
    #[must_use]
    pub const fn original(&self) -> &'a [u8] {
        self.original
    }

    #[doc = r" Positive native record identity, independent of labels and update order."]
    #[must_use]
    pub const fn created_index(&self) -> u64 {
        self.created_index
    }

    #[doc = r" Positive native index; never synthesized from creation or arrival order."]
    #[must_use]
    pub const fn updated_index(&self) -> u64 {
        self.updated_index
    }
}
impl fmt::Debug for PageRecord<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PageRecord([redacted])")
    }
}

#[doc = r" Closed failures omit native response and request contents."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum DecodeError {
    #[doc = r" Caller byte bound is outside the supported range."]
    #[error("Core Lightning response byte limit is out of range")]
    InvalidLimits,
    #[doc = r" Full body exceeds the caller's bound."]
    #[error("Core Lightning response exceeds byte limit")]
    PayloadTooLarge,
    #[doc = r" Response status does not report HTTP success."]
    #[error("Core Lightning response has non-success HTTP status")]
    HttpStatus,
    #[doc = r" Syntax, duplicate keys, nesting, or top-level shape is invalid."]
    #[error("invalid Core Lightning response JSON: {0}")]
    InvalidJson(Cause),
    #[doc = r" A modeled field or returned request constraint is invalid."]
    #[error("invalid Core Lightning response field: {0}")]
    InvalidField(Cause),
    #[doc = r" A creation identity is absent, nonpositive, malformed, or repeated."]
    #[error("Core Lightning record has invalid or repeated creation identity: {0}")]
    InvalidIdentity(Cause),
    #[doc = r" More records were returned than requested."]
    #[error("Core Lightning response exceeds requested record limit")]
    PageTooLarge,
    #[doc = r" Native traversal indexes are absent, nonpositive, below start, or unordered."]
    #[error("invalid Core Lightning page index order")]
    InvalidOrder,
    #[doc = r" A next positive cursor cannot represent the returned final position."]
    #[error("Core Lightning page cursor is exhausted")]
    CursorExhausted,
}

impl fmt::Debug for Response<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Self::GetInfo(_) => "GetInfo",
            Self::ChannelMoves(_) => "ChannelMoves",
            Self::ChainMoves(_) => "ChainMoves",
            Self::PeerChannels(_) => "PeerChannels",
            Self::Funds(_) => "Funds",
            Self::Transactions(_) => "Transactions",
            Self::ClosedChannels(_) => "ClosedChannels",
            Self::Invoices(_) => "Invoices",
            Self::Forwards(_) => "Forwards",
            Self::SendPays(_) => "SendPays",
        };
        f.debug_struct(name).finish_non_exhaustive()
    }
}
