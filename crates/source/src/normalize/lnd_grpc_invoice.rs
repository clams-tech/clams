#![doc = r" Pure protobuf row normalization for LND gRPC invoice rows."]
#![doc = r""]
#![doc = r" Row bytes are exact `lnrpc.Invoice` protobuf message bytes (not REST JSON)"]
#![doc = r" from a structurally checked [`crate::lnd_grpc`] page. They are retained"]
#![doc = r" unchanged under [`crate::RecordEncoding::Protobuf`]."]
#![doc = r""]
#![doc = r" [`identity`] recovers the wire-safe stable identity from exact row bytes and"]
#![doc = r" [`decode`] decodes one row under the shared LND invoice semantics."]

use crate::{DatasetKind, SourceProtocol};

mod decode;
mod identity;

pub use decode::decode_lnd_grpc_invoice_record;

#[doc = r" Protocol family shared with the REST sibling; the gRPC source version"]
#[doc = r" carries the transport separation."]
pub(super) const PROTOCOL: SourceProtocol = SourceProtocol::Lnd;
#[doc = r" gRPC invoice rows normalize only in the invoices dataset."]
pub(super) const DATASET: DatasetKind = DatasetKind::Invoices;
#[doc = r" `lnrpc.Invoice.add_index` field number."]
pub(super) const ADD_INDEX_FIELD: u32 = 16;
#[doc = r" `lnrpc.Invoice.settle_index` field number."]
pub(super) const SETTLE_INDEX_FIELD: u32 = 17;
#[doc = r" `lnrpc.Invoice.state` field number."]
pub(super) const STATE_FIELD: u32 = 21;
