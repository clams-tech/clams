#![doc = r" CLN REST transport error type."]
use clams_http::Kind;

#[doc = r" Closed failures that never retain endpoint, credential, request, or response content."]
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[doc = r" Invalid API root."]
    #[error("invalid Core Lightning REST endpoint")]
    InvalidEndpoint,
    #[doc = r" Invalid resource bounds."]
    #[error("invalid Core Lightning REST request limits")]
    InvalidLimits,
    #[doc = r" Explicit CA bundle was empty or malformed."]
    #[error("invalid Core Lightning REST certificate authority")]
    InvalidCertificateAuthority,
    #[doc = r" HTTP client could not be initialized."]
    #[error("Core Lightning REST client initialization failed")]
    ClientSetup,
    #[doc = r" Endpoint DNS lookup failed or exceeded the bounded address result."]
    #[error("Core Lightning REST endpoint DNS resolution failed")]
    DnsResolution,
    #[doc = r" The bounded DNS resolver is busy."]
    #[error("Core Lightning REST client is busy")]
    Busy,
    #[doc = r" Closed request parameters could not be encoded."]
    #[error("Core Lightning REST request encoding failed")]
    RequestEncoding,
    #[doc = r" The request is outside the credential's validated sync profile."]
    #[error("Core Lightning REST request is outside the rune read profile")]
    RequestProfileMismatch,
    #[doc = r" Request or body transfer failed."]
    #[error("Core Lightning REST transport failed")]
    Transport,
    #[doc = r" Configured request deadline elapsed."]
    #[error("Core Lightning REST request timed out")]
    Timeout,
    #[doc = r" Response exceeded the configured byte limit."]
    #[error("Core Lightning REST response exceeded its byte limit")]
    ResponseTooLarge,
}

#[doc = r" Reduces a typed transport failure to this crate's closed, content-free error."]
impl From<clams_http::Error> for Error {
    fn from(error: clams_http::Error) -> Self {
        match error.kind() {
            Kind::InvalidEndpoint => Self::InvalidEndpoint,
            Kind::InvalidLimits => Self::InvalidLimits,
            Kind::InvalidCertificateAuthority => Self::InvalidCertificateAuthority,
            Kind::ClientSetup => Self::ClientSetup,
            Kind::DnsResolution => Self::DnsResolution,
            Kind::Busy => Self::Busy,
            Kind::RequestEncoding | Kind::InvalidCredential => Self::RequestEncoding,
            Kind::Transport => Self::Transport,
            Kind::Timeout => Self::Timeout,
            Kind::ResponseTooLarge => Self::ResponseTooLarge,
        }
    }
}
