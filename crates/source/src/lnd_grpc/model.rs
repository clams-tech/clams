#![doc = r" Public decoded-response model for the LND gRPC profile."]

mod channels;
mod feeds;

use crate::Cause;
use crate::lnd_rest::NodeInfo;
use std::fmt;

pub use channels::{ChannelRecord, ClosedChannelSnapshot, OpenChannelSnapshot};
pub use feeds::{ForwardPage, ForwardRecord, TransactionPage, TransactionRecord};

#[doc = r" Successful native response; no variant establishes economic ownership."]
#[derive(Clone, PartialEq, Eq)]
pub enum Response<'a> {
    #[doc = r" Node identity and network to crosscheck against explicit configuration."]
    GetInfo(NodeInfo),
    #[doc = r" Current invoice states; individual semantics require normalization."]
    Invoices(InvoicePage<'a>),
    #[doc = r" Current outgoing payment states; individual semantics require"]
    #[doc = r" normalization."]
    Payments(PaymentPage<'a>),
    #[doc = r" Settled forwarding events inside a fixed inclusive time range;"]
    #[doc = r" individual semantics require normalization."]
    Forwards(ForwardPage<'a>),
    #[doc = r" Wallet transactions in a fixed inclusive height range; individual"]
    #[doc = r" semantics require normalization."]
    Transactions(TransactionPage<'a>),
    #[doc = r" Current open channels from one bounded snapshot; individual semantics"]
    #[doc = r" require normalization."]
    OpenChannels(OpenChannelSnapshot<'a>),
    #[doc = r" Current closed channels from one bounded snapshot; individual"]
    #[doc = r" semantics require normalization."]
    ClosedChannels(ClosedChannelSnapshot<'a>),
}

#[doc = r" Observations bound to the whole original protobuf body, including unknown"]
#[doc = r" fields."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedResponse<'a> {
    #[doc = r" Request-specific observations, with borrowed exact nested message"]
    #[doc = r" bytes."]
    pub response: Response<'a>,
}

#[doc = r" Closed failures omit native response and request contents."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum DecodeError {
    #[doc = r" Caller byte bound is outside the supported range."]
    #[error("LND gRPC response byte limit is out of range")]
    InvalidLimits,
    #[doc = r" Full body exceeds the caller's bound."]
    #[error("LND gRPC response exceeds byte limit")]
    PayloadTooLarge,
    #[doc = r" The request has no bounded gRPC envelope in this profile."]
    #[error("LND gRPC request is not supported")]
    UnsupportedRequest,
    #[doc = r" Malformed protobuf wire format or unsupported wire encoding."]
    #[error("invalid LND protobuf wire format: {0}")]
    InvalidWire(Cause),
    #[doc = r" A non-repeated protocol field appears more than once."]
    #[error("duplicate LND protobuf field")]
    DuplicateField,
    #[doc = r" A modeled field or returned node assertion is invalid."]
    #[error("invalid LND protobuf field: {0}")]
    InvalidField(Cause),
    #[doc = r" More records were returned than requested."]
    #[error("LND response exceeds requested record limit")]
    PageTooLarge,
    #[doc = r" Native indexes are absent, nonpositive, below the offset, or unordered."]
    #[error("invalid LND page index order: {0}")]
    InvalidOrder(Cause),
}

#[doc = r" Explicit response byte bound, checked before parsing or hashing."]
#[doc = r""]
#[doc = r" Uses the same range contract as the REST profile's caller bound."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub(super) max_payload_bytes: usize,
}

impl Limits {
    #[doc = r" Constructs a byte limit within the supported range."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects zero or a limit exceeding the shared maximum."]
    #[must_use = "limit construction can fail"]
    pub const fn new(max_payload_bytes: usize) -> Result<Self, DecodeError> {
        if max_payload_bytes == 0 || max_payload_bytes > crate::lnd_rest::MAX_RESPONSE_BYTES {
            return Err(DecodeError::InvalidLimits);
        }
        Ok(Self { max_payload_bytes })
    }
}

#[doc = r" A structurally checked page in one of LND's native index domains."]
#[derive(Clone, PartialEq, Eq)]
pub struct IndexedRows<Record> {
    pub(super) rows: Vec<Record>,
    pub(super) next_offset: u64,
}

#[doc = r" A structurally checked page in LND's add-index domain."]
pub type InvoicePage<'a> = IndexedRows<InvoiceRecord<'a>>;

#[doc = r" A structurally checked page in LND's payment-index domain."]
pub type PaymentPage<'a> = IndexedRows<PaymentRecord<'a>>;

impl<Record> IndexedRows<Record> {
    #[doc = r" Exact nested message slices in strictly increasing native-index order."]
    #[must_use]
    pub fn rows(&self) -> &[Record] {
        &self.rows
    }

    #[doc = r" Exclusive native offset for the next request."]
    #[must_use]
    pub const fn next_offset(&self) -> u64 {
        self.next_offset
    }

    #[doc = r" Whether this empty response seals the current enumeration."]
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
}

impl<Record> fmt::Debug for IndexedRows<Record> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("IndexedRows([redacted])")
    }
}

#[doc = r" One exact nested invoice message and its source-native identity."]
#[derive(Clone, PartialEq, Eq)]
pub struct InvoiceRecord<'a> {
    pub(super) original: &'a [u8],
    pub(super) add_index: u64,
}

impl<'a> InvoiceRecord<'a> {
    #[doc = r" Borrows the exact nested message bytes, preserving unknown fields."]
    #[must_use]
    pub const fn original(&self) -> &'a [u8] {
        self.original
    }

    #[doc = r" Positive native invoice identity and traversal position."]
    #[must_use]
    pub const fn add_index(&self) -> u64 {
        self.add_index
    }
}
impl fmt::Debug for InvoiceRecord<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("InvoiceRecord([redacted])")
    }
}

#[doc = r" One exact nested payment message and its source-native identity."]
#[derive(Clone, PartialEq, Eq)]
pub struct PaymentRecord<'a> {
    pub(super) original: &'a [u8],
    pub(super) payment_index: u64,
}

impl<'a> PaymentRecord<'a> {
    #[doc = r" Borrows the exact nested message bytes, preserving unknown fields."]
    #[must_use]
    pub const fn original(&self) -> &'a [u8] {
        self.original
    }

    #[doc = r" Positive native payment identity and traversal position."]
    #[must_use]
    pub const fn payment_index(&self) -> u64 {
        self.payment_index
    }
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
