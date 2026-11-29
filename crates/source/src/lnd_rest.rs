#![doc = r" Bounded offline LND REST decoding with exact current-state record slices."]
#![doc = r""]
#![doc = r" Callers retain the full request, HTTP status, and original response before"]
#![doc = r" decoding. LND's forward invoice and payment traversals are exclusive. A"]
#![doc = r" nonempty page, including a short page, always requires another request; only"]
#![doc = r" an empty page seals its current enumeration stream, except that a short pending-only"]
#![doc = r" invoice page ends the open-invoice listing."]

use crate::Cause;
use bitcoin::{Network, secp256k1::PublicKey};
use std::fmt;

mod channel_snapshot;
mod decode;
mod forward_page;
mod import;
mod index_fields;
mod invoice_page;
mod native_request;
mod offset_page;
mod page;
mod payment_page;
mod request;
mod transaction_page;

pub use crate::normalize::{LndChannelIdentity, LndChannelIdentityError, identify_lnd_channel};
pub use channel_snapshot::{ChannelSnapshotRecord, ClosedChannelSnapshot, OpenChannelSnapshot};
pub use decode::decode_response;
pub use forward_page::{ForwardPage, ForwardPageRecord};
pub use import::{
    LndImportDataset, LndImportRecords, LndImportRow, LndImportTransaction,
    MAX_IMPORT_RECORDS as MAX_LND_IMPORT_RECORDS, decode_import_dataset,
};
pub use invoice_page::{InvoiceKind, InvoicePage, InvoicePageRecord};
pub use native_request::{
    ChannelSnapshotRequest, NativeRequestError, TransactionModeError, TransactionPageRequest,
    TransactionPaginationMode, transaction_mode_for_node_version,
};
pub use offset_page::{OffsetPage, OffsetRecord};
pub use payment_page::{PaymentKind, PaymentPage, PaymentPageRecord};
pub use request::{
    ForwardPageCursor, ForwardPageRequest, ForwardRequestError, InvoicePageRequest,
    PaymentPageRequest, Request, RequestError,
};
pub use transaction_page::{TransactionPage, TransactionPageRecord};

#[doc = r" Maximum exact response body accepted by the REST and gRPC page decoders."]
pub const MAX_RESPONSE_BYTES: usize = 16_000_000;
#[doc = r" Maximum records covered by one bounded page and downstream ingest transaction."]
pub const MAX_PAGE_RECORDS: u16 = 1000;

#[doc = r" Native schema identity shared by durable fetch and source preparation."]
#[must_use]
pub fn source_version() -> crate::SourceVersion {
    crate::SourceVersion {
        protocol: crate::SourceProtocol::Lnd,
        api: "lnd-rest-current-state-v1".into(),
        record: 1,
    }
}

#[doc = r" Current source-owned normalization dependencies for this live profile."]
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

#[doc = r" Successful native response; no variant establishes economic ownership."]
#[derive(Clone, PartialEq, Eq)]
pub enum Response<'a> {
    #[doc = r" Node identity and network to crosscheck against explicit configuration."]
    GetInfo(NodeInfo),
    #[doc = r" Current invoice states; individual semantics require normalization."]
    Invoices(InvoicePage<'a>),
    #[doc = r" Current outgoing payment states; individual semantics require normalization."]
    Payments(PaymentPage<'a>),
    #[doc = r" Settled forwarding events; individual semantics require normalization."]
    Forwards(ForwardPage<'a>),
    #[doc = r" Wallet transaction rows with consensus-proven identities."]
    Transactions(TransactionPage<'a>),
    #[doc = r" Current open channels, identified only by exact funding outpoint."]
    OpenChannels(OpenChannelSnapshot<'a>),
    #[doc = r" Current closed channels, identified only by exact funding outpoint."]
    ClosedChannels(ClosedChannelSnapshot<'a>),
}

#[doc = r" Node assertions; the caller must verify identity and network before ingestion."]
#[derive(Clone, PartialEq, Eq)]
pub struct NodeInfo {
    #[doc = r" Compressed secp256k1 node public key; never economic-owner evidence."]
    pub id: PublicKey,
    #[doc = r" Explicit native Bitcoin network assertion."]
    pub network: Network,
    #[doc = r" Bounded native software version, separate from the decoder contract."]
    pub version: String,
}

#[doc = r" Closed failures omit native response and request contents."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum DecodeError {
    #[doc = r" Caller byte bound is outside the supported range."]
    #[error("LND response byte limit is out of range")]
    InvalidLimits,
    #[doc = r" Full body exceeds the caller's bound."]
    #[error("LND response exceeds byte limit")]
    PayloadTooLarge,
    #[doc = r" Response status does not report HTTP success."]
    #[error("LND response has non-success HTTP status")]
    HttpStatus,
    #[doc = r" Syntax, duplicate keys, nesting, or top-level shape is invalid."]
    #[error("invalid LND response JSON: {0}")]
    InvalidJson(Cause),
    #[doc = r" A modeled field or returned request constraint is invalid."]
    #[error("invalid LND response field: {0}")]
    InvalidField(Cause),
    #[doc = r" More records were returned than requested."]
    #[error("LND response exceeds requested record limit: {0}")]
    PageTooLarge(Cause),
    #[doc = r" Native indexes are absent, nonpositive, below the offset, or unordered."]
    #[error("invalid LND page index order: {0}")]
    InvalidOrder(Cause),
}

impl fmt::Debug for Response<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Self::GetInfo(_) => "GetInfo",
            Self::Invoices(_) => "Invoices",
            Self::Payments(_) => "Payments",
            Self::Forwards(_) => "Forwards",
            Self::Transactions(_) => "Transactions",
            Self::OpenChannels(_) => "OpenChannels",
            Self::ClosedChannels(_) => "ClosedChannels",
        };
        f.debug_struct(name).finish_non_exhaustive()
    }
}

impl fmt::Debug for NodeInfo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("NodeInfo([redacted])")
    }
}
