#![doc = r" Offline decoding of retained native channel funding fields."]
#![doc = r""]
#![doc = r" These records are partial observations, not proof of the initial protocol"]
#![doc = r" exchange. Callers must retain the payload and bind supplemental opening"]
#![doc = r" evidence to its observation, network, outpoint, and source-local participant."]
#![doc = r" Current balances, opener flags, and capacity never establish contributions."]

use crate::Cause;
use crate::{OriginalPayload, SourceProtocol};
use bitcoin::OutPoint;

mod closed;
mod decode;
#[cfg(feature = "lnd-grpc")]
mod grpc;
pub use closed::decode_lnd_closed_funding_record;
pub use decode::{decode_cln_funding_record, decode_lnd_funding_record};
#[cfg(feature = "lnd-grpc")]
pub use grpc::{
    decode_lnd_archived_closed_funding_record, decode_lnd_grpc_closed_funding_record,
    decode_lnd_grpc_funding_record,
};

#[doc = r" The source-relative initiator, without any inference about contributions."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FundingOpener {
    #[doc = r" The reporting node initiated the channel."]
    Local,
    #[doc = r" Its peer initiated the channel."]
    Remote,
}

#[doc = r" Native opening-push evidence, preserving its original precision."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeFundingPush {
    #[doc = r" CLN's exact `funding.pushed_msat`."]
    ExactMsat(u64),
    #[doc = r" LND's `push_amount_sat`, truncated from its initial millisatoshi balance."]
    #[doc = r""]
    #[doc = r" A value of zero permits an actual push of 0 through 999 millisatoshis."]
    TruncatedSat(u64),
}

#[doc = r" Decoded native fields anchored to one funding outpoint and retained payload."]
#[doc = r""]
#[doc = r" No missing field is defaulted to zero. LND does not expose either funding"]
#[doc = r" contribution in `ListChannels`. Native records do not establish BOLT v1/v2 or"]
#[doc = r" funding keys, and absence of splice markers does not prove an original opening."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeFundingRecord {
    protocol: SourceProtocol,
    outpoint: OutPoint,
    capacity_sat: Option<u64>,
    local_contribution_sat: Option<u64>,
    remote_contribution_sat: Option<u64>,
    push: Option<NativeFundingPush>,
    opener: Option<FundingOpener>,
}

impl NativeFundingRecord {
    #[doc = r" Source family whose explicitly named RPC record was decoded."]
    #[must_use]
    pub const fn protocol(&self) -> SourceProtocol {
        self.protocol
    }
    #[doc = r" Exact native funding anchor; never inferred from a channel identifier."]
    #[must_use]
    pub const fn outpoint(&self) -> OutPoint {
        self.outpoint
    }
    #[doc = r" Observed capacity in whole satoshis, not a contribution."]
    #[must_use]
    pub const fn capacity_sat(&self) -> Option<u64> {
        self.capacity_sat
    }
    #[doc = r" Explicit CLN contribution by the reporting node, when retained."]
    #[must_use]
    pub const fn local_contribution_sat(&self) -> Option<u64> {
        self.local_contribution_sat
    }
    #[doc = r" Explicit CLN contribution by the peer, when retained."]
    #[must_use]
    pub const fn remote_contribution_sat(&self) -> Option<u64> {
        self.remote_contribution_sat
    }
    #[doc = r" Opening push with native precision; absence is not zero."]
    #[must_use]
    pub const fn push(&self) -> Option<NativeFundingPush> {
        self.push
    }
    #[doc = r" Explicit source-relative initiator, when retained."]
    #[must_use]
    pub const fn opener(&self) -> Option<FundingOpener> {
        self.opener
    }
    #[doc = r" Whether the peer opened this channel and pushed a positive amount to the"]
    #[doc = r" reporting node."]
    #[must_use]
    pub const fn pushed_by_peer(&self) -> bool {
        matches!(self.opener, Some(FundingOpener::Remote))
            && matches!(
                self.push,
                Some(NativeFundingPush::ExactMsat(amount) | NativeFundingPush::TruncatedSat(amount))
                    if amount > 0
            )
    }
}

#[doc = r" A malformed, incomplete, conflicting, or unsupported native record."]
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FundingDecodeError {
    #[doc = r" Caller-supplied payload bound was exceeded."]
    #[error("funding payload exceeds byte limit")]
    PayloadTooLarge,
    #[doc = r" The retained payload encoding does not match the selected decoder."]
    #[error("funding decoder does not accept this payload encoding")]
    UnsupportedEncoding,
    #[doc = r" JSON syntax or native record structure is invalid, including duplicate fields."]
    #[error("invalid native funding JSON: {0}")]
    InvalidJson(Cause),
    #[doc = r" Malformed protobuf row or invalid modeled wire fields."]
    #[error("invalid native funding protobuf: {0}")]
    InvalidProtobuf(Cause),
    #[doc = r" The record lacks an exact funding anchor."]
    #[error("missing native funding field: {0}")]
    MissingField(&'static str),
    #[doc = r" A known native field is malformed or not exactly representable."]
    #[error("invalid native funding field: {0}: {1}")]
    InvalidField(&'static str, Cause),
    #[doc = r" Independently retained amounts disagree."]
    #[error("conflicting native funding amounts")]
    ConflictingAmounts,
    #[doc = r" The record describes a feature outside this opening-only decoder."]
    #[error("unsupported native funding feature: {0}")]
    Unsupported(&'static str),
}

pub(super) fn metadata(
    payload: &OriginalPayload,
    max_bytes: usize,
    encoding: crate::RecordEncoding,
) -> Result<(), FundingDecodeError> {
    if payload.bytes.len() > max_bytes {
        return Err(FundingDecodeError::PayloadTooLarge);
    }
    if payload.encoding != encoding {
        return Err(FundingDecodeError::UnsupportedEncoding);
    }
    Ok(())
}
