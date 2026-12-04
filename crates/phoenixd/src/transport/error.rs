#![doc = r" phoenixd transport error type."]
use clams_http::Kind;

#[doc = r" Closed failures that never retain endpoint, credential, request, or response content."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[doc = r" Invalid API root."]
    #[error("invalid Phoenixd HTTP endpoint")]
    InvalidEndpoint,
    #[doc = r" An onion endpoint requires a configured Tor `SOCKS5h` proxy."]
    #[error("Phoenixd onion endpoint requires a Tor proxy")]
    TorProxyRequired,
    #[doc = r" Invalid caller-asserted limited-access password."]
    #[error("invalid Phoenixd limited-access credential")]
    InvalidCredential,
    #[doc = r" Invalid resource bounds."]
    #[error("invalid Phoenixd HTTP request limits")]
    InvalidLimits,
    #[doc = r" Invalid closed request parameters."]
    #[error("invalid Phoenixd HTTP request")]
    InvalidRequest,
    #[doc = r" Explicit CA bundle was empty, over-limit, or malformed."]
    #[error("invalid Phoenixd HTTP certificate authority")]
    InvalidCertificateAuthority,
    #[doc = r" HTTP client could not be initialized."]
    #[error("Phoenixd HTTP client initialization failed")]
    ClientSetup,
    #[doc = r" Endpoint DNS lookup failed or exceeded the bounded address result."]
    #[error("Phoenixd endpoint DNS resolution failed")]
    DnsResolution,
    #[doc = r" The bounded DNS resolver is busy."]
    #[error("Phoenixd HTTP client is busy")]
    Busy,
    #[doc = r" Closed request could not be encoded."]
    #[error("Phoenixd HTTP request encoding failed")]
    RequestEncoding,
    #[doc = r" Request or body transfer failed."]
    #[error("Phoenixd HTTP transport failed")]
    Transport,
    #[doc = r" Configured request deadline elapsed."]
    #[error("Phoenixd HTTP request timed out")]
    Timeout,
    #[doc = r" Response exceeded the configured byte limit."]
    #[error("Phoenixd HTTP response exceeded its byte limit")]
    ResponseTooLarge,
}

impl From<clams_http::Error> for Error {
    fn from(error: clams_http::Error) -> Self {
        match error.kind() {
            Kind::InvalidEndpoint | Kind::DisallowedAddress => Self::InvalidEndpoint,
            Kind::TorProxyRequired => Self::TorProxyRequired,
            Kind::InvalidLimits => Self::InvalidLimits,
            Kind::InvalidCertificateAuthority => Self::InvalidCertificateAuthority,
            Kind::ClientSetup => Self::ClientSetup,
            Kind::DnsResolution => Self::DnsResolution,
            Kind::Busy => Self::Busy,
            Kind::RequestEncoding => Self::RequestEncoding,
            Kind::InvalidCredential => Self::InvalidCredential,
            Kind::Timeout => Self::Timeout,
            Kind::ResponseTooLarge => Self::ResponseTooLarge,
            Kind::Transport | Kind::Cancelled | _ => Self::Transport,
        }
    }
}
