#![doc = r" Offline native historical channel-close observations, without accounting inference."]
use crate::Cause;
use crate::SourceProtocol;
use bitcoin::{OutPoint, Txid};
mod decode;
#[cfg(feature = "lnd-grpc")]
mod grpc;
pub(crate) use decode::lnd_closing_fields;
pub use decode::{decode_cln_closing_record, decode_lnd_closing_record};
#[cfg(feature = "lnd-grpc")]
pub(crate) use grpc::close_summary;
#[cfg(feature = "lnd-grpc")]
pub use grpc::decode_lnd_grpc_closing_record;

#[doc = r" Explicit native initiator evidence."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClosingInitiator {
    #[doc = r" Reporting node."]
    Local,
    #[doc = r" Peer."]
    Remote,
    #[doc = r" Both participants."]
    Both,
    #[doc = r" Native source explicitly reports unknown."]
    Unknown,
}
#[doc = r" Native LND closure classification, not protocol evidence."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeCloseType {
    #[doc = r" Reported cooperative close."]
    Cooperative,
    #[doc = r" Reported local force close."]
    LocalForce,
    #[doc = r" Reported remote force close."]
    RemoteForce,
    #[doc = r" Reported breach close."]
    Breach,
    #[doc = r" Funding canceled."]
    FundingCanceled,
    #[doc = r" Channel abandoned."]
    Abandoned,
}
impl NativeCloseType {
    #[doc = r" The LND `ClosureType` with this native enum number, if it is known."]
    pub(crate) const fn from_lnd_number(number: u64) -> Option<Self> {
        match number {
            0 => Some(Self::Cooperative),
            1 => Some(Self::LocalForce),
            2 => Some(Self::RemoteForce),
            3 => Some(Self::Breach),
            4 => Some(Self::FundingCanceled),
            5 => Some(Self::Abandoned),
            _ => None,
        }
    }
}
impl ClosingInitiator {
    #[doc = r" The LND `Initiator` with this native enum number, if it is known."]
    pub(crate) const fn from_lnd_number(number: u64) -> Option<Self> {
        match number {
            0 => Some(Self::Unknown),
            1 => Some(Self::Local),
            2 => Some(Self::Remote),
            3 => Some(Self::Both),
            _ => None,
        }
    }
}
#[doc = r" Immutable partial native observation. Absence never implies zero or completeness."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeClosingRecord {
    protocol: SourceProtocol,
    outpoint: OutPoint,
    short_channel_id: Option<u64>,
    closing_txid: Option<Txid>,
    close_height: Option<u32>,
    last_commitment_txid: Option<Txid>,
    capacity_sat: Option<u64>,
    final_to_us_msat: Option<u64>,
    to_us_msat: Option<u64>,
    settled_balance_sat: Option<u64>,
    time_locked_balance_sat: Option<u64>,
    opener: Option<ClosingInitiator>,
    closer: Option<ClosingInitiator>,
    close_type: Option<NativeCloseType>,
    close_cause: Option<String>,
}
impl NativeClosingRecord {
    #[doc = r" Native source family."]
    #[must_use]
    pub const fn protocol(&self) -> SourceProtocol {
        self.protocol
    }
    #[doc = r" Native funding outpoint."]
    #[must_use]
    pub const fn outpoint(&self) -> OutPoint {
        self.outpoint
    }
    #[doc = r" LND short channel ID (`chan_id`); zero and absence stay unknown."]
    #[must_use]
    pub const fn short_channel_id(&self) -> Option<u64> {
        self.short_channel_id
    }
    #[doc = r" LND transaction that ultimately closed the channel."]
    #[must_use]
    pub const fn closing_txid(&self) -> Option<Txid> {
        self.closing_txid
    }
    #[doc = r" CLN final commitment or accepted mutual close; not necessarily the closing transaction."]
    #[must_use]
    pub const fn last_commitment_txid(&self) -> Option<Txid> {
        self.last_commitment_txid
    }
    #[doc = r" Observed channel capacity."]
    #[must_use]
    pub const fn capacity_sat(&self) -> Option<u64> {
        self.capacity_sat
    }
    #[doc = r" CLN `final_to_us_msat`, not an actual closing output or proven allocation."]
    #[doc = r" Native CLN closure construction separately rounds balances and deducts fees."]
    #[must_use]
    pub const fn final_to_us_msat(&self) -> Option<u64> {
        self.final_to_us_msat
    }
    #[doc = r" Separately retained current owed balance; never substituted for final balance."]
    #[must_use]
    pub const fn to_us_msat(&self) -> Option<u64> {
        self.to_us_msat
    }
    #[doc = r" LND settled balance at closure; not a pre-fee allocation."]
    #[must_use]
    pub const fn settled_balance_sat(&self) -> Option<u64> {
        self.settled_balance_sat
    }
    #[doc = r" LND sum of time-locked outputs at closure."]
    #[must_use]
    pub const fn time_locked_balance_sat(&self) -> Option<u64> {
        self.time_locked_balance_sat
    }
    #[doc = r" Explicit source-relative opening initiator."]
    #[must_use]
    pub const fn opener(&self) -> Option<ClosingInitiator> {
        self.opener
    }
    #[doc = r" Explicit source-relative closing initiator."]
    #[must_use]
    pub const fn closer(&self) -> Option<ClosingInitiator> {
        self.closer
    }
    #[doc = r" LND reported positive close height; protobuf zero and absence stay unknown."]
    #[doc = r" A node observation only, never proof of inclusion."]
    #[must_use]
    pub const fn close_height(&self) -> Option<u32> {
        self.close_height
    }
    #[doc = r" LND reported close type; not proof of a cooperative protocol exchange."]
    #[must_use]
    pub const fn close_type(&self) -> Option<NativeCloseType> {
        self.close_type
    }
    #[doc = r" CLN reported cause, which does not establish close type or fee payer."]
    #[must_use]
    pub fn close_cause(&self) -> Option<&str> {
        self.close_cause.as_deref()
    }
}
#[doc = r" Invalid native payload or unsupported native field."]
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ClosingDecodeError {
    #[doc = r" Payload exceeds caller byte bound."]
    #[error("closing payload exceeds byte limit")]
    PayloadTooLarge,
    #[doc = r" The payload encoding does not match the selected decoder."]
    #[error("closing decoder does not accept this payload encoding")]
    UnsupportedEncoding,
    #[doc = r" Malformed JSON, duplicate keys, or non-object record."]
    #[error("invalid native closing JSON: {0}")]
    InvalidJson(Cause),
    #[doc = r" Malformed protobuf row or duplicated scalar field."]
    #[error("invalid native closing protobuf: {0}")]
    InvalidProtobuf(Cause),
    #[doc = r" Required anchor missing."]
    #[error("missing native closing field: {0}")]
    MissingField(&'static str),
    #[doc = r" Malformed or unrepresentable field."]
    #[error("invalid native closing field: {0}: {1}")]
    InvalidField(&'static str, Cause),
}
