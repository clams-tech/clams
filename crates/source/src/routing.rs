#![doc = r" Bounded native channel anchors for transaction routing, without protocol acceptance."]
#![doc = r""]
#![doc = r" Callers retain the original payload. Unmodeled channel types, leases and splices"]
#![doc = r" do not remove an observed funding anchor or establish ordinary Bitcoin purpose."]
use crate::Cause;
use crate::{SourceProtocol, closing::NativeCloseType};
use bitcoin::{OutPoint, Txid, hashes::sha256};
mod anchors;
mod decode;
#[cfg(feature = "lnd-grpc")]
mod grpc;
mod identity;
pub use decode::decode_channel_record;
#[cfg(feature = "lnd-grpc")]
pub use grpc::decode_lnd_closed_channel_record;

#[doc = r" Exact RPC record shape selected by the fetch layer."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelRecordKind {
    #[doc = r" CLN `listpeerchannels.channels[]`."]
    ClnPeerChannel,
    #[doc = r" CLN `listclosedchannels.closedchannels[]`."]
    ClnClosedChannel,
    #[doc = r" LND `ListChannels.channels[]`."]
    LndOpenChannel,
    #[doc = r" LND `ClosedChannels.channels[]`."]
    LndClosedChannel,
}
#[doc = r" Selected routing facts, bound to the exact original record bytes."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeChannelRecord {
    kind: ChannelRecordKind,
    funding_outpoint: OutPoint,
    additional_funding_outpoints: Vec<OutPoint>,
    resolutions: Vec<NativeResolutionAnchor>,
    delayed_return: Option<OutPoint>,
    commitment_txids: Vec<Txid>,
    closing_txid: Option<Txid>,
    last_commitment_txid: Option<Txid>,
    close_type: Option<NativeCloseType>,
    capacity_sat: Option<u64>,
    cln_identity: Option<ClnChannelIdentity>,
}

#[doc = r" Native historical channel identity; aliases do not establish ownership."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClnChannelIdentity {
    #[doc = r" Exact native channel ID, including v2 IDs unrelated to an outpoint XOR."]
    pub channel_id: sha256::Hash,
    #[doc = r" Canonical short-channel ID and local/remote aliases, sorted and unique."]
    pub aliases: Vec<String>,
}
impl NativeChannelRecord {
    #[doc = r" Optional CLN identity explicitly present in the original response."]
    #[must_use]
    pub const fn cln_identity(&self) -> Option<&ClnChannelIdentity> {
        self.cln_identity.as_ref()
    }
    #[doc = r" RPC record shape supplied by fetch."]
    #[must_use]
    pub const fn kind(&self) -> ChannelRecordKind {
        self.kind
    }
    #[doc = r" Native source family."]
    #[must_use]
    pub const fn protocol(&self) -> SourceProtocol {
        match self.kind {
            ChannelRecordKind::ClnPeerChannel | ChannelRecordKind::ClnClosedChannel => {
                SourceProtocol::Cln
            }
            ChannelRecordKind::LndOpenChannel | ChannelRecordKind::LndClosedChannel => {
                SourceProtocol::Lnd
            }
        }
    }
    #[doc = r" Exact observed funding anchor; not proof of protocol validity."]
    #[must_use]
    pub const fn funding_outpoint(&self) -> OutPoint {
        self.funding_outpoint
    }
    #[doc = r" Additional CLN inflight funding anchors, sorted and unique, excluding primary."]
    #[doc = r" Their presence does not establish whether a candidate is active or a splice."]
    #[must_use]
    pub fn additional_funding_outpoints(&self) -> &[OutPoint] {
        &self.additional_funding_outpoints
    }
    #[doc = "The delayed output CLN currently names for return to this node’s wallet."]
    #[must_use]
    pub const fn delayed_return(&self) -> Option<OutPoint> {
        self.delayed_return
    }
    #[doc = r" Exact LND resolution anchors, without ownership or settlement inference."]
    #[must_use]
    pub fn resolutions(&self) -> &[NativeResolutionAnchor] {
        &self.resolutions
    }
    #[doc = r" CLN candidate commitment transaction identifiers, sorted and unique."]
    #[must_use]
    pub fn commitment_txids(&self) -> &[Txid] {
        &self.commitment_txids
    }
    #[doc = r" LND reported ultimate closing transaction."]
    #[must_use]
    pub const fn closing_txid(&self) -> Option<Txid> {
        self.closing_txid
    }
    #[doc = r" CLN commitment or accepted mutual close, without disambiguation."]
    #[must_use]
    pub const fn last_commitment_txid(&self) -> Option<Txid> {
        self.last_commitment_txid
    }
    #[doc = r" Explicit LND native classification; absence is not cooperative close."]
    #[must_use]
    pub const fn close_type(&self) -> Option<NativeCloseType> {
        self.close_type
    }
    #[doc = r" Every transaction the row names: fundings, closing, commitments, resolution outpoints and sweeps."]
    #[must_use]
    pub fn transaction_ids(&self) -> Vec<Txid> {
        std::iter::once(self.funding_outpoint.txid)
            .chain(
                self.additional_funding_outpoints
                    .iter()
                    .map(|point| point.txid),
            )
            .chain(self.delayed_return.map(|point| point.txid))
            .chain(self.closing_txid)
            .chain(self.last_commitment_txid)
            .chain(self.commitment_txids.iter().copied())
            .chain(
                self.resolutions
                    .iter()
                    .map(|resolution| resolution.outpoint().txid),
            )
            .chain(
                self.resolutions
                    .iter()
                    .filter_map(NativeResolutionAnchor::sweep_txid),
            )
            .collect()
    }
    #[doc = r" Native capacity, if explicitly supplied and exactly representable in sats."]
    #[must_use]
    pub const fn capacity_sat(&self) -> Option<u64> {
        self.capacity_sat
    }
}
#[doc = r" Invalid payload or selected routing field. Diagnostics never contain payload text."]
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ChannelDecodeError {
    #[doc = r" Caller byte bound exceeded."]
    #[error("channel payload exceeds byte limit")]
    PayloadTooLarge,
    #[doc = r" The decoder does not accept this payload encoding."]
    #[error("channel decoder does not accept this payload encoding")]
    UnsupportedEncoding,
    #[doc = r" Malformed protobuf row or invalid modeled wire fields."]
    #[error("invalid native channel protobuf: {0}")]
    InvalidProtobuf(Cause),
    #[doc = r" Invalid JSON, duplicate keys, excessive nesting, or non-object record."]
    #[error("invalid native channel JSON: {0}")]
    InvalidJson(Cause),
    #[doc = r" Required anchor absent."]
    #[error("missing native channel field: {0}")]
    MissingField(&'static str),
    #[doc = r" Selected field malformed or unsupported."]
    #[error("invalid native channel field: {0}: {1}")]
    InvalidField(&'static str, Cause),
}

#[doc = r" Exact LND `ResolutionType`; unknown native values are rejected, never defaulted."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NativeResolutionType {
    #[doc = r" `ANCHOR`: anchor output of the closing commitment."]
    Anchor,
    #[doc = r" `INCOMING_HTLC`: HTLC offered to this node."]
    IncomingHtlc,
    #[doc = r" `OUTGOING_HTLC`: HTLC offered by this node."]
    OutgoingHtlc,
    #[doc = r" `COMMIT`: this node's commitment balance output."]
    Commit,
}
#[doc = r" Exact LND `ResolutionOutcome`, recorded as reported and not proof of a spend."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NativeResolutionOutcome {
    #[doc = r" `CLAIMED`: the resolver reports the output as claimed by this node."]
    Claimed,
    #[doc = r" `UNCLAIMED`: the resolver reports the output as not claimed."]
    Unclaimed,
    #[doc = r" `ABANDONED`: the resolver abandoned the output."]
    Abandoned,
    #[doc = r" `FIRST_STAGE`: only the first HTLC stage was resolved."]
    FirstStage,
    #[doc = r" `TIMEOUT`: the HTLC was resolved by timeout."]
    Timeout,
}
#[doc = r" Native LND close resolution: outpoint, exact type, outcome, amount and optional sweep."]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct NativeResolutionAnchor {
    outpoint: OutPoint,
    resolution_type: NativeResolutionType,
    outcome: NativeResolutionOutcome,
    amount_sat: u64,
    sweep_txid: Option<Txid>,
}
impl NativeResolutionAnchor {
    #[doc = r" Exact native resolution type."]
    #[must_use]
    pub const fn resolution_type(&self) -> NativeResolutionType {
        self.resolution_type
    }
    #[doc = r" Exact native resolution outcome, as reported by the resolver."]
    #[must_use]
    pub const fn outcome(&self) -> NativeResolutionOutcome {
        self.outcome
    }
    #[doc = r" Exact native `amount_sat`, representable as a non-negative `int64`."]
    #[must_use]
    pub const fn amount_sat(&self) -> u64 {
        self.amount_sat
    }
    #[doc = r" Exact output reported by the native resolver."]
    #[must_use]
    pub const fn outpoint(&self) -> OutPoint {
        self.outpoint
    }
    #[doc = r" Sweep identifier, absent when the native resolver has no spending transaction."]
    #[must_use]
    pub const fn sweep_txid(&self) -> Option<Txid> {
        self.sweep_txid
    }
}
