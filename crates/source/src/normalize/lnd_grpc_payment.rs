#![doc = r" Pure protobuf row normalization for LND gRPC payment rows."]
#![doc = r""]
#![doc = r" Row bytes are exact `lnrpc.Payment` protobuf message bytes (not REST JSON)"]
#![doc = r" from a structurally checked [`crate::lnd_grpc`] page. They are retained"]
#![doc = r" unchanged under [`crate::RecordEncoding::Protobuf`]."]
#![doc = r""]
#![doc = r" [`decode`] decodes one row under the shared LND payment semantics."]

use crate::{DatasetKind, SourceProtocol};

mod decode;

pub use decode::decode_lnd_grpc_payment_record;

#[doc = r" Protocol family shared with the REST sibling; the gRPC source version"]
#[doc = r" carries the transport separation."]
pub(super) const PROTOCOL: SourceProtocol = SourceProtocol::Lnd;
#[doc = r" gRPC payment rows normalize only in the payments dataset."]
pub(super) const DATASET: DatasetKind = DatasetKind::Payments;
