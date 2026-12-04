#![doc = r" CLN REST transport error type."]
use clams_http::Kind;

#[doc = r" Closed failures that never retain endpoint, credential, request, or response content."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[doc = r" Invalid API root."]
    #[error("invalid Core Lightning REST endpoint")]
    InvalidEndpoint,
    #[doc = r" An onion endpoint was requested without an explicit `SOCKS5h` Tor proxy."]
    #[error("Core Lightning REST onion endpoint requires an explicit SOCKS5h Tor proxy")]
    TorProxyRequired,
    #[doc = r" A resolved IP address is disallowed by the endpoint IP policy."]
    #[error("Core Lightning REST resolved endpoint address is disallowed by policy")]
    DisallowedAddress,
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
    #[doc = r" Request or body transfer failed."]
    #[error("Core Lightning REST transport failed")]
    Transport,
    #[doc = r" The caller cancelled the request."]
    #[error("Core Lightning REST request cancelled")]
    Cancelled,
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
            Kind::TorProxyRequired => Self::TorProxyRequired,
            Kind::DisallowedAddress => Self::DisallowedAddress,
            Kind::InvalidLimits => Self::InvalidLimits,
            Kind::InvalidCertificateAuthority => Self::InvalidCertificateAuthority,
            Kind::ClientSetup => Self::ClientSetup,
            Kind::DnsResolution => Self::DnsResolution,
            Kind::Busy => Self::Busy,
            Kind::RequestEncoding | Kind::InvalidCredential => Self::RequestEncoding,
            Kind::Cancelled => Self::Cancelled,
            Kind::Timeout => Self::Timeout,
            Kind::ResponseTooLarge => Self::ResponseTooLarge,
            Kind::Transport | _ => Self::Transport,
        }
    }
}
