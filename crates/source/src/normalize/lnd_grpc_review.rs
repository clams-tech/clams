#![doc = r" Exact-protobuf row identity for LND gRPC `Transaction`, `Channel`,"]
#![doc = r" and `ChannelCloseSummary` rows."]
#![doc = r""]
#![doc = r" Row bytes are exact lnrpc protobuf message bytes (not REST JSON) from a"]
#![doc = r" structurally checked [`crate::lnd_grpc`] page. They are retained unchanged"]
#![doc = r" under [`crate::RecordEncoding::Protobuf`] as review-only source evidence."]
#![doc = r" The node's own wallet and channel views do not establish ownership,"]
#![doc = r" confirmation, custody, or exact amounts, so these rows never produce"]
#![doc = r" canonical facts and never route through the REST JSON decoder."]
#![doc = r""]
#![doc = r" [`identity`] recovers the stable transaction or funding-outpoint identity"]
#![doc = r" from the exact row bytes. The transaction identity is the claimed txid as"]
#![doc = r" delivered. No ownership, confirmation, or accounting fact is inferred at any"]
#![doc = r" step."]

mod identity;

use crate::{DatasetKind, SourceProtocol};

pub use identity::decode_lnd_grpc_channel_funding_outpoint;
pub(super) use identity::{channel_row_identity, transaction_row_identity};

#[doc = r" Protocol family shared with the REST sibling; the gRPC source version"]
#[doc = r" carries the transport separation."]
pub(super) const PROTOCOL: SourceProtocol = SourceProtocol::Lnd;
#[doc = r" gRPC transaction rows are retained only in the transactions dataset."]
pub(super) const TRANSACTIONS: DatasetKind = DatasetKind::Transactions;
#[doc = r" gRPC open-channel rows are retained only in the open channels dataset."]
pub(super) const OPEN_CHANNELS: DatasetKind = DatasetKind::OpenChannels;
#[doc = r" gRPC closed-channel rows are retained only in the closed channels dataset."]
pub(super) const CLOSED_CHANNELS: DatasetKind = DatasetKind::ClosedChannels;
