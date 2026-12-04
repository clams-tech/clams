#![doc = r" Esplora client error type."]
use clams_http::Kind;

#[doc = r" Safe failure categories. Underlying HTTP errors may contain secrets and are not retained."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[doc = r" Invalid API root."]
    #[error("invalid Esplora endpoint")]
    InvalidEndpoint,
    #[doc = r" An onion endpoint requires a configured Tor `SOCKS5h` proxy."]
    #[error("Esplora onion endpoint requires a Tor proxy")]
    TorProxyRequired,
    #[doc = r" Invalid resource bounds."]
    #[error("invalid Esplora request limits")]
    InvalidLimits,
    #[doc = r" HTTP client could not be initialized."]
    #[error("Esplora HTTP client initialization failed")]
    ClientSetup,
    #[doc = r" Endpoint DNS lookup failed or exceeded the bounded address result."]
    #[error("Esplora endpoint DNS resolution failed")]
    DnsResolution,
    #[doc = r" The bounded DNS resolver is busy."]
    #[error("Esplora HTTP client is busy")]
    Busy,
    #[doc = "The server certificate did not authenticate the endpoint."]
    #[error(
        "TLS server certificate rejected; check the endpoint name, --ca-file or saved certificate"
    )]
    CertificateRejected,
    #[doc = r" Request or body transfer failed."]
    #[error("Esplora HTTP transport failed")]
    Transport,
    #[doc = r" The configured request deadline elapsed."]
    #[error("Esplora HTTP request timed out")]
    Timeout,
    #[doc = r" Response exceeded the configured body limit."]
    #[error("Esplora HTTP response exceeded its byte limit")]
    ResponseTooLarge,
}

impl From<clams_http::Error> for Error {
    #[doc = r" Reduce a transport failure to its content-free category; sources can hold endpoint text."]
    fn from(error: clams_http::Error) -> Self {
        if error.is_certificate_rejection() {
            return Self::CertificateRejected;
        }
        match error.kind() {
            Kind::InvalidEndpoint | Kind::DisallowedAddress => Self::InvalidEndpoint,
            Kind::TorProxyRequired => Self::TorProxyRequired,
            Kind::InvalidLimits => Self::InvalidLimits,
            Kind::InvalidCertificateAuthority
            | Kind::ClientSetup
            | Kind::RequestEncoding
            | Kind::InvalidCredential => Self::ClientSetup,
            Kind::DnsResolution => Self::DnsResolution,
            Kind::Busy => Self::Busy,
            Kind::Timeout => Self::Timeout,
            Kind::ResponseTooLarge => Self::ResponseTooLarge,
            Kind::Transport | Kind::Cancelled | _ => Self::Transport,
        }
    }
}
