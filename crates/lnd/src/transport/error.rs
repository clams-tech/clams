#![doc = r" LND REST transport error type."]
use clams_http::Kind;


#[doc = r" Closed failures that never retain endpoint, credential, request, or body content."]
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[doc = r" Invalid HTTPS API root."]
    #[error("invalid LND REST endpoint")]
    InvalidEndpoint,
    #[doc = r" Invalid resource bounds."]
    #[error("invalid LND REST request limits")]
    InvalidLimits,
    #[doc = r" Explicit CA bundle was empty, oversized, or malformed."]
    #[error("invalid LND REST certificate authority")]
    InvalidCertificateAuthority,
    #[doc = r" HTTP client could not be initialized."]
    #[error("LND REST client initialization failed")]
    ClientSetup,
    #[doc = r" Endpoint DNS lookup failed or exceeded the bounded address result."]
    #[error("LND REST endpoint DNS resolution failed")]
    DnsResolution,
    #[doc = r" The bounded DNS resolver is busy."]
    #[error("LND REST client is busy")]
    Busy,
    #[doc = r" Closed request could not be represented as an HTTP request."]
    #[error("LND REST request encoding failed")]
    RequestEncoding,
    #[doc = r" Macaroon cannot be sent as a request header."]
    #[error("invalid LND REST macaroon")]
    InvalidMacaroon,
    #[doc = r" Credential profile does not permit native transaction or channel reads."]
    #[error("LND credential profile does not permit native fetch")]
    CredentialProfile,
    #[doc = r" Request or body transfer failed."]
    #[error("LND REST transport failed")]
    Transport,
    #[doc = r" Configured request deadline elapsed."]
    #[error("LND REST request timed out")]
    Timeout,
    #[doc = r" Response exceeded the configured byte limit."]
    #[error("LND REST response exceeded its byte limit")]
    ResponseTooLarge,
}

impl From<clams_http::Error> for Error {
    fn from(error: clams_http::Error) -> Self {
        match error.kind() {
            Kind::InvalidEndpoint => Self::InvalidEndpoint,
            Kind::InvalidLimits => Self::InvalidLimits,
            Kind::InvalidCertificateAuthority => Self::InvalidCertificateAuthority,
            Kind::ClientSetup => Self::ClientSetup,
            Kind::DnsResolution => Self::DnsResolution,
            Kind::Busy => Self::Busy,
            Kind::RequestEncoding => Self::RequestEncoding,
            Kind::InvalidCredential => Self::InvalidMacaroon,
            Kind::Transport => Self::Transport,
            Kind::Timeout => Self::Timeout,
            Kind::ResponseTooLarge => Self::ResponseTooLarge,
        }
    }
}
