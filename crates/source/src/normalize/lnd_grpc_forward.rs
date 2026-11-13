#![doc = r" Pure protobuf row normalization for LND gRPC `ForwardingEvent` rows."]
#![doc = r""]
#![doc = r" Row bytes are exact `lnrpc.ForwardingEvent` protobuf message bytes (not"]
#![doc = r" REST JSON) from a structurally checked [`crate::lnd_grpc`] page. They are"]
#![doc = r" retained unchanged under [`crate::RecordEncoding::Protobuf`]."]
#![doc = r""]
#![doc = r" [`identity`] recovers the native `timestamp_ns` identity from exact row"]
#![doc = r" bytes and [`decode`] decodes one row under the shared LND forward semantics."]

use crate::{DatasetKind, SourceProtocol};

mod decode;
mod identity;

pub use decode::decode_lnd_grpc_forward_record;

#[doc = r" Protocol family shared with the REST sibling; the gRPC source version"]
#[doc = r" carries the transport separation."]
pub(super) const PROTOCOL: SourceProtocol = SourceProtocol::Lnd;
#[doc = r" gRPC forward rows normalize only in the forwards dataset."]
pub(super) const DATASET: DatasetKind = DatasetKind::Forwards;
