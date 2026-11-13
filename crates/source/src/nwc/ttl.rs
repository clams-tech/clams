#![doc = "NWC request and authorization lifetimes with their bounds."]
use std::num::TryFromIntError;

const MAX_REQUEST_TTL_SECONDS: u16 = 30;
const MAX_AUTHORIZATION_TTL_SECONDS: u16 = 300;

#[doc = r" Lifetime outside the fixed NWC transport or session profile."]
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum TtlError {
    #[doc = r" Request expiration is outside `1..=30` seconds."]
    #[error("invalid NWC request lifetime")]
    InvalidRequest,
    #[doc = r" Authorization lifetime is outside `1..=300` seconds."]
    #[error("invalid NWC authorization lifetime")]
    InvalidAuthorization,
    #[doc = r" The lifetime does not fit the supported second range."]
    #[error("NWC lifetime is outside the supported range")]
    OutOfRange(#[from] TryFromIntError),
}

#[doc = r" Checked short lifetime placed on every signed request."]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RequestTtl(u16);

impl RequestTtl {
    #[doc = r" Constructs a request lifetime in `1..=30` seconds."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects zero and lifetimes above the fixed transport profile."]
    pub const fn new(seconds: u16) -> Result<Self, TtlError> {
        if seconds == 0 || seconds > MAX_REQUEST_TTL_SECONDS {
            return Err(TtlError::InvalidRequest);
        }
        Ok(Self(seconds))
    }

    #[doc = r" Constructs the lifetime between a signed creation second and its expiration second."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects an expiration before creation or a span outside `1..=30` seconds."]
    pub fn between(created_at: u64, expires_at: u64) -> Result<Self, TtlError> {
        let seconds = expires_at
            .checked_sub(created_at)
            .ok_or(TtlError::InvalidRequest)?;
        Self::new(u16::try_from(seconds)?)
    }

    #[doc = r" Lifetime in whole seconds."]
    #[must_use]
    pub fn seconds(self) -> u64 {
        u64::from(self.0)
    }
}

#[doc = r" Checked lifetime for one read-only declaration."]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AuthorizationTtl(u16);

impl AuthorizationTtl {
    #[doc = r" Constructs an authorization lifetime in `1..=300` seconds."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects zero and lifetimes above the fixed session profile."]
    pub const fn new(seconds: u16) -> Result<Self, TtlError> {
        if seconds == 0 || seconds > MAX_AUTHORIZATION_TTL_SECONDS {
            return Err(TtlError::InvalidAuthorization);
        }
        Ok(Self(seconds))
    }

    #[doc = r" Constructs the lifetime between an authorization start and its inclusive end second."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects an end before the start or a span outside `1..=300` seconds."]
    pub fn between(authorized_at: u64, expires_at: u64) -> Result<Self, TtlError> {
        let seconds = expires_at
            .checked_sub(authorized_at)
            .ok_or(TtlError::InvalidAuthorization)?;
        Self::new(u16::try_from(seconds)?)
    }

    #[doc = r" Lifetime in whole seconds."]
    #[must_use]
    pub fn seconds(self) -> u64 {
        u64::from(self.0)
    }
}

