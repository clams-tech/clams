#![doc = r" Bounded decoding of decrypted Nostr Wallet Connect response plaintext."]
#![doc = r""]
#![doc = r" This module does not perform networking or encryption. Event signatures and"]
#![doc = r" authorship are trusted as delivered by the configured relay."]

use crate::Cause;
use std::fmt;

mod decode;
mod event;
mod limits;
mod model;
mod network;
mod relay_endpoint;
mod relay_limits;
mod relay_status;
mod request;
mod ttl;

pub use decode::decode_response;
pub(crate) use decode::decode_stored_candidate;
pub use event::{
    EventRecord, ReceivedEvent, RejectedEvent, Rejection, RejectionReason, parse_event,
    validate_info_fields, validate_response_fields,
};
pub use limits::{
    MAX_EVENT_TAGS, MAX_NIP44_ENCODED_BYTES, MAX_PLAINTEXT_BYTES, MAX_SIGNED_EVENT_BYTES,
};
pub use model::{
    Bolt11Details, Candidate, DecodedResponse, Direction, GetInfo, LegacyBolt11Record,
    Millisatoshi, Network, PaymentDetails, PaymentHash, PaymentRecord, PaymentState, PaymentType,
    Preimage, Response, ServiceError, TransactionPage, UnixSeconds,
};
pub use network::NwcNetwork;
pub use relay_endpoint::{RelayEndpoint, RelayEndpointError};
pub use relay_limits::{
    MAX_EXCHANGE_READ_BYTES, MAX_EXCHANGE_WRITE_BYTES, MAX_RELAY_HANDSHAKE_BYTES, MAX_RELAYS,
    MAX_SESSION_CALLS,
};
pub use relay_status::{RelayAcknowledgement, RelayCallFailureKind, RelayCloseStatus};
pub use request::{ListTransactionsRequest, LookupSelector, Request, RequestError, TransactionId};
pub use ttl::{AuthorizationTtl, RequestTtl, TtlError};

#[doc = r" Maximum decrypted plaintext accepted by this source contract."]
pub const MAX_RESPONSE_BYTES: usize = 64 * 1024;
#[doc = r" Maximum transaction candidates accepted in one NWC-05 page."]
pub const MAX_PAGE_RECORDS: u8 = 20;
#[doc = r" Maximum methods or extensions accepted from `get_info`."]
pub const MAX_CAPABILITIES: usize = 64;

#[doc = r" Native schema identity shared by durable NWC fetch and normalization."]
#[must_use]
pub fn source_version() -> crate::SourceVersion {
    crate::SourceVersion {
        protocol: crate::SourceProtocol::Nwc,
        api: "nwc-05-09-bolt11-current-view-v1".into(),
        record: 1,
    }
}

#[doc = r" Current source-owned normalization dependencies for this NWC profile."]
#[must_use]
pub const fn normalization_version() -> crate::NormalizationVersion {
    crate::NormalizationVersion {
        decoder: crate::CURRENT_DECODER_VERSION,
        schema: 1,
        policy: 1,
        ownership: 1,
    }
}

#[doc = r" Caller-selected plaintext byte bound within the protocol maximum."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub(super) max_payload_bytes: usize,
}

impl Limits {
    #[doc = r" Constructs a nonzero byte limit no greater than [`MAX_RESPONSE_BYTES`]."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns a safe error when the requested limit is outside that range."]
    pub const fn new(max_payload_bytes: usize) -> Result<Self, DecodeError> {
        if max_payload_bytes == 0 || max_payload_bytes > MAX_RESPONSE_BYTES {
            return Err(DecodeError::InvalidLimits);
        }
        Ok(Self { max_payload_bytes })
    }
}

#[doc = r" Closed decoding failures containing no plaintext, identifiers, or amounts."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum DecodeError {
    #[doc = r" Caller byte bound is zero or exceeds the supported maximum."]
    #[error("NWC plaintext byte limit is out of range")]
    InvalidLimits,
    #[doc = r" Exact decrypted plaintext exceeds the caller's byte bound."]
    #[error("NWC plaintext exceeds byte limit")]
    PayloadTooLarge,
    #[doc = r" JSON syntax, duplicate keys, nesting, or top-level shape is invalid."]
    #[error("invalid NWC response JSON: {0}")]
    InvalidJson(Cause),
    #[doc = r" `result_type` does not equal the outstanding request method."]
    #[error("NWC response method does not match request")]
    MethodMismatch,
    #[doc = r" The envelope does not contain exactly one non-null result or error."]
    #[error("invalid NWC response result/error envelope")]
    InvalidEnvelope,
    #[doc = r" A modeled response field is missing when required, invalid, or out of bounds."]
    #[error("invalid NWC response field")]
    InvalidField,
    #[doc = r" A stable or protocol selector identifier is missing or malformed."]
    #[error("invalid NWC response identifier: {0}")]
    InvalidIdentity(Cause),
    #[doc = r" A lookup response does not match the exact requested selector."]
    #[error("NWC lookup response identity mismatch")]
    IdentityMismatch,
    #[doc = r" A transaction page exceeds the request's bounded record count."]
    #[error("NWC transaction page exceeds requested record limit")]
    PageTooLarge,
    #[doc = r" A page record falls outside the fixed request time window."]
    #[error("NWC transaction falls outside requested time range")]
    InvalidRange,
    #[doc = r" Offset plus returned records cannot be represented."]
    #[error("NWC transaction page offset is exhausted: {0}")]
    CursorExhausted(Cause),
    #[doc = r" Capability or extension list exceeds its fixed count bound."]
    #[error("NWC capability list exceeds count limit")]
    TooManyCapabilities,
}

impl fmt::Debug for DecodedResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DecodedResponse").finish_non_exhaustive()
    }
}

impl DecodedResponse {
    pub(super) const fn new(response: Response) -> Self {
        Self { response }
    }
}
