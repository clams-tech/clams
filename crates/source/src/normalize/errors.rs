#![doc = "Normalization errors."]
use super::{AmountError, DatasetKind, Error, IdentityError, SourceProtocol, TimestampError};
use crate::Cause;

#[doc = r" A source decoding or normalization failure."]
#[derive(Debug, Error)]
pub enum NormalizeError {
    #[doc = r" The caller's payload or edge bound was exceeded."]
    #[error("{resource} size {actual} exceeds limit {limit}")]
    LimitExceeded {
        #[doc = r" Bounded resource."]
        resource: &'static str,
        #[doc = r" Observed count or byte length."]
        actual: u64,
        #[doc = r" Configured maximum."]
        limit: u64,
    },
    #[doc = r" The requested offline decoder contract is not implemented."]
    #[error("decoder version {version} is unsupported")]
    UnsupportedDecoderVersion {
        #[doc = r" Requested decoder version."]
        version: u32,
    },
    #[doc = r" The source record is valid, but its semantics are not supported by this decoder."]
    #[error("unsupported {} {} record: {detail}", .protocol.as_str(), .dataset.as_str())]
    UnsupportedRecord {
        #[doc = r" Source protocol."]
        protocol: SourceProtocol,
        #[doc = r" Source dataset."]
        dataset: DatasetKind,
        #[doc = r" Safe fixed semantic detail."]
        detail: &'static str,
    },
    #[doc = r" NWC bytes were not a successful lookup bound to the retained selector."]
    #[error("invalid selector-bound NWC lookup response: {0}")]
    InvalidNwcLookup(Cause),
    #[doc = r" NWC returned a method-bound service error instead of a native payment record."]
    #[error("NWC lookup did not return a native payment record")]
    UnsuccessfulNwcLookup,
    #[doc = r" The source JSON is malformed."]
    #[error("invalid source JSON")]
    InvalidJson(#[source] serde_json::Error),
    #[doc = r" A field is missing, malformed, or inconsistent."]
    #[error("invalid {} {} record: {detail}", .protocol.as_str(), .dataset.as_str())]
    InvalidRecord {
        #[doc = r" Source protocol."]
        protocol: SourceProtocol,
        #[doc = r" Source dataset."]
        dataset: DatasetKind,
        #[doc = r" Safe field-level detail."]
        detail: String,
        #[doc = r" Lower-level failure class, or `Rejected` when a domain rule failed."]
        #[source]
        cause: Cause,
    },
    #[doc = r" A stable identity could not be represented."]
    #[error("invalid stable identity")]
    Identity(#[from] IdentityError),
    #[doc = r" A timestamp field is outside the supported exact representation."]
    #[error("invalid source timestamp")]
    Timestamp(#[from] TimestampError),
    #[doc = r" Exact amount construction failed."]
    #[error("invalid source amount")]
    Amount(#[from] AmountError),
}

impl From<NormalizeError> for Cause {
    fn from(error: NormalizeError) -> Self {
        match error {
            NormalizeError::InvalidRecord { cause, .. }
            | NormalizeError::InvalidNwcLookup(cause) => cause,
            NormalizeError::InvalidJson(source) => Self::from(source),
            NormalizeError::Identity(_) => Self::Identifier,
            NormalizeError::Timestamp(_) => Self::Timestamp,
            NormalizeError::LimitExceeded { .. }
            | NormalizeError::UnsupportedDecoderVersion { .. }
            | NormalizeError::UnsupportedRecord { .. }
            | NormalizeError::UnsuccessfulNwcLookup
            | NormalizeError::Amount(_) => Self::Rejected,
        }
    }
}
