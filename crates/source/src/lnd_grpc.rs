#![doc = r" Bounded offline LND gRPC protobuf decoding with exact nested record slices."]
#![doc = r""]
#![doc = r" This is the wire-format sibling of [`crate::lnd_rest`]. Callers retain the"]
#![doc = r" full request, the exact protobuf message bytes, and the fetch"]
#![doc = r" evidence before decoding; the input is the bare gRPC message body, with"]
#![doc = r" any transport framing already removed by the caller."]
#![doc = r""]
#![doc = r" Decoding is pure and bounded: no I/O, no accounting policy, no JSON"]
#![doc = r" conversion, and no re-serialization. Envelopes are walked field by field"]
#![doc = r" with prost encoding helpers; record slices borrow the exact nested message"]
#![doc = r" bytes from the caller's buffer, preserving unknown fields. Only the"]
#![doc = r" `canonical` methods re-encode: they reorder fields and map entries, and"]
#![doc = r" drop open-channel clocks, so equal facts archive as equal bytes. Retained state"]
#![doc = r" is at most the row reference vector (bounded by the requested row cap),"]
#![doc = r" and the next exclusive offset."]
#![doc = r""]
#![doc = r" Strictness: malformed tags, lengths, and varints are rejected; group wire"]
#![doc = r" types are malformed for this lnrpc surface and rejected; a known field"]
#![doc = r" declared with the wrong wire type (including a 32-bit fixed width) is"]
#![doc = r" rejected by the generated lnrpc decoder. A"]
#![doc = r" non-repeated protocol field appearing twice is rejected. Unknown future"]
#![doc = r" fields are accepted, consumed without content checks, and preserved in the"]
#![doc = r" borrowed slices; unknown 32-bit and 64-bit fixed fields are"]
#![doc = r" consumed as opaque values of their exact wire width. Duplicate detection"]
#![doc = r" covers the envelope offsets, the node assertions, and the row top level;"]
#![doc = r" content deeper than row top level is validated only for wire structure and"]
#![doc = r" known nested messages, not for duplicate scalar fields."]
#![doc = r""]
#![doc = r" LND's forward invoice and payment traversals are exclusive. A nonempty"]
#![doc = r" page, including a short page, always requires another request; only an"]
#![doc = r" empty page seals its current enumeration stream. A checked node identity"]
#![doc = r" remains a provider assertion: compare it with configuration before"]
#![doc = r" ingesting any records."]

mod canonical;
mod channels;
mod decode;
mod forward;
mod get_info;
mod invoice;
mod model;
mod page;
mod payment;
mod scan;
mod transaction;

pub(crate) use channels::{CHANNEL_SCALARS, CLOSE_SUMMARY_SCALARS};
pub(crate) use forward::{EVENT_SCALARS, EVENT_TIMESTAMP_FIELD, EVENT_TIMESTAMP_NS_FIELD};
pub(crate) use invoice::INVOICE_SCALARS;
pub(crate) use scan::{ScanError, scan};
pub(crate) use transaction::TRANSACTION_SCALARS;

pub use decode::decode_response;

#[doc = r" Native schema identity shared by durable fetch and source preparation."]
#[doc = r""]
#[doc = r" The API label is deliberately distinct from"]
#[doc = r" [`crate::lnd_rest::source_version`] so gRPC protobuf records are never"]
#[doc = r" accidentally decoded or normalized under the REST JSON contract, or vice"]
#[doc = r" versa, even though both belong to the LND protocol family."]
#[must_use]
pub fn source_version() -> crate::SourceVersion {
    crate::lnd_grpc_identity::source_version()
}

#[doc = r" Current source-owned normalization dependencies for this live profile."]
#[doc = r""]
#[doc = r" This baseline uses the same values as"]
#[doc = r" [`crate::lnd_rest::normalization_version`], but it is a separate transport"]
#[doc = r" identity: it applies to decoded protobuf message rows, not REST JSON."]
#[doc = r" Retained gRPC `Invoice`, `ForwardingEvent`, and `Payment` rows decode under this"]
#[doc = r" identity through the corresponding `decode_lnd_grpc_*_record` entry points."]
#[must_use]
pub const fn normalization_version() -> crate::NormalizationVersion {
    crate::lnd_grpc_identity::normalization_version()
}
pub use crate::normalize::{
    decode_lnd_grpc_forward_record, decode_lnd_grpc_invoice_record, decode_lnd_grpc_payment_record,
};
pub use model::{
    ChannelRecord, ClosedChannelSnapshot, DecodeError, DecodedResponse, ForwardPage, ForwardRecord,
    IndexedRows, InvoicePage, InvoiceRecord, Limits, OpenChannelSnapshot, PaymentPage,
    PaymentRecord, Response, TransactionPage, TransactionRecord,
};
