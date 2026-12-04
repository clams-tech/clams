#![doc = r" bitcoind client error type."]
use clams_http::Kind;

#[doc = r" Safe failure categories. Underlying I/O errors may contain secrets and are not retained."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum Error {
    #[doc = r" Invalid Bitcoin Core RPC endpoint."]
    #[error("invalid Bitcoin Core RPC endpoint")]
    InvalidEndpoint,
    #[doc = r" An onion endpoint requires a configured Tor `SOCKS5h` proxy."]
    #[error("Bitcoin Core RPC onion endpoint requires a Tor proxy")]
    TorProxyRequired,
    #[doc = r" Invalid resource bounds."]
    #[error("invalid Bitcoin Core RPC request limits")]
    InvalidLimits,
    #[doc = r" Cookie file is missing, oversized, or not `user:pass`."]
    #[error("invalid Bitcoin Core RPC cookie")]
    InvalidCookie,
    #[doc = r" HTTP client could not be initialized."]
    #[error("Bitcoin Core RPC client initialization failed")]
    ClientSetup,
    #[doc = r" Endpoint DNS lookup failed or exceeded the bounded address result."]
    #[error("Bitcoin Core RPC endpoint DNS resolution failed")]
    DnsResolution,
    #[doc = r" The bounded DNS resolver is busy."]
    #[error("Bitcoin Core RPC client is busy")]
    Busy,
    #[doc = r" Request or body transfer failed."]
    #[error("Bitcoin Core RPC transport failed")]
    Transport,
    #[doc = r" The configured request deadline elapsed."]
    #[error("Bitcoin Core RPC request timed out")]
    Timeout,
    #[doc = r" Response exceeded the configured body limit."]
    #[error("Bitcoin Core RPC response exceeded its byte limit")]
    ResponseTooLarge,
}

impl From<clams_http::Error> for Error {
    #[doc = r" Reduce a transport failure to its content-free category; sources can hold endpoint text."]
    fn from(error: clams_http::Error) -> Self {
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
