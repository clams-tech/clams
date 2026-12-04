#![doc = r" Bounded offline decoding for Phoenixd's native v0.9.1 read API."]
#![doc = r""]
#![doc = r" Native payment JSON reports whole-satoshi amounts, so millisatoshi precision"]
#![doc = r" is lost. Supported rows decode into typed payment records; unsupported rows stay"]
#![doc = r" exact byte slices for review."]

use crate::Cause;

mod decode;
mod model;
mod page;
mod request;

pub use decode::decode_response;
pub use model::{
    ByteRange, DecodedResponse, NativeHash32, PaymentIdentity, PaymentPage, PaymentReviewReason,
    PaymentRow, Response, ReviewRecord,
};
pub use request::{PaymentPageRequest, Profile, Request, RequestError};

#[doc = r" Exact source version for one supported native profile."]
#[must_use]
pub fn source_version(profile: Profile) -> crate::SourceVersion {
    crate::SourceVersion {
        protocol: crate::SourceProtocol::Phoenixd,
        api: profile.name().to_owned(),
        record: 1,
    }
}

#[doc = r" Maximum exact response body compatible with archived evidence."]
pub const MAX_RESPONSE_BYTES: usize = 768 * 1024 - 16_384;
#[doc = r" Maximum returned payment records charged before retaining the next record."]
pub const MAX_PAGE_RECORDS: u16 = 500;
#[doc = r" Maximum modeled short native string."]
pub const MAX_NATIVE_TEXT_BYTES: usize = 4096;
#[doc = r" Maximum retained invoice string inside one already body-bounded record."]
pub const MAX_INVOICE_BYTES: usize = 64 * 1024;

pub(crate) fn native_nonnegative_long(value: &serde_json::Value) -> Option<u64> {
    value
        .as_u64()
        .filter(|value| *value <= i64::MAX.unsigned_abs())
}

#[doc = r" Explicit resource limits checked before and during parsing."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub(crate) payload_bytes: usize,
    pub(crate) page_records: u16,
}

impl Limits {
    #[doc = r" Construct limits within the native profile's public ceilings."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects zero values or values above the public response/record caps."]
    pub const fn new(max_payload_bytes: usize, max_page_records: u16) -> Result<Self, DecodeError> {
        if max_payload_bytes == 0
            || max_payload_bytes > MAX_RESPONSE_BYTES
            || max_page_records == 0
            || max_page_records > MAX_PAGE_RECORDS
        {
            return Err(DecodeError::InvalidLimits);
        }
        Ok(Self {
            payload_bytes: max_payload_bytes,
            page_records: max_page_records,
        })
    }
}

#[doc = r" Closed failures omit response and request contents."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum DecodeError {
    #[doc = r" Caller limits are outside the supported range."]
    #[error("Phoenixd native response limits are out of range")]
    InvalidLimits,
    #[doc = r" Full body exceeds the caller's byte bound."]
    #[error("Phoenixd native response exceeds byte limit")]
    PayloadTooLarge,
    #[doc = r" Response status does not report HTTP success."]
    #[error("Phoenixd native response has non-success HTTP status")]
    HttpStatus,
    #[doc = r" Syntax, duplicate keys, nesting, or top-level shape is invalid."]
    #[error("invalid Phoenixd native response JSON: {0}")]
    InvalidJson(Cause),
    #[doc = r" More payment rows were returned than either explicit record bound."]
    #[error("Phoenixd native payment page exceeds its record limit")]
    PageTooLarge,
}
