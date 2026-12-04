#![doc = r" LND macaroon decoding error type."]
use libmacaroon::MacaroonError;
use reqwest::header::InvalidHeaderValue;

use super::LndAuthorityError;

#[doc = r" Secret-safe macaroon preflight failures."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum LndMacaroonError {
    #[doc = r" The binary credential is empty or exceeds its input bound."]
    #[error("invalid LND macaroon length")]
    InvalidLength,
    #[doc = r" The outer macaroon is not one canonical V2 binary value."]
    #[error("invalid LND macaroon encoding")]
    InvalidEncoding,
    #[doc = r" The bakery identifier is malformed, uses another version, or declares an"]
    #[doc = r" operation without an entity or action."]
    #[error("invalid LND macaroon identifier")]
    InvalidIdentifier,
    #[doc = r" The declared permissions are not read-only or miss a required method."]
    #[error(transparent)]
    Authority(#[from] LndAuthorityError),
}

#[doc = r" Macaroon preflight failures retained with their sources until they reduce to"]
#[doc = r" the secret-safe [`LndMacaroonError`]."]
#[derive(Debug, thiserror::Error)]
pub(super) enum MacaroonFailure {
    #[error("outer macaroon could not be decoded")]
    Decode(#[source] MacaroonError),
    #[error("macaroon could not be re-encoded canonically")]
    Reencode(#[source] MacaroonError),
    #[error("re-encoded macaroon is not URL-safe base64")]
    Base64(#[source] base64::DecodeError),
    #[error("macaroon is not a valid header value")]
    Header(#[source] InvalidHeaderValue),
    #[error("bakery identifier could not be decoded")]
    Identifier(#[source] prost::DecodeError),
}

impl From<MacaroonFailure> for LndMacaroonError {
    fn from(failure: MacaroonFailure) -> Self {
        match failure {
            MacaroonFailure::Decode(_)
            | MacaroonFailure::Reencode(_)
            | MacaroonFailure::Base64(_)
            | MacaroonFailure::Header(_) => Self::InvalidEncoding,
            MacaroonFailure::Identifier(_) => Self::InvalidIdentifier,
        }
    }
}
