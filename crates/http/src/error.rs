#![doc = r" HTTP client error kinds and their classification."]
use std::{error::Error as StdError, io, time::Instant};

#[doc = r" Closed classification of a transport failure that retains no endpoint, credential, request, or body content."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    #[doc = r" The API root or a joined request URL is invalid."]
    InvalidEndpoint,
    #[doc = r" An onion endpoint was requested without an explicit `SOCKS5h` Tor proxy."]
    TorProxyRequired,
    #[doc = r" A resolved IP address is disallowed by the endpoint IP policy."]
    DisallowedAddress,
    #[doc = r" Request or body bounds are invalid."]
    InvalidLimits,
    #[doc = r" Explicit CA input was empty, oversized, or malformed."]
    InvalidCertificateAuthority,
    #[doc = r" The HTTP client could not be initialized."]
    ClientSetup,
    #[doc = r" Endpoint DNS lookup failed or exceeded its bounded result."]
    DnsResolution,
    #[doc = r" The bounded DNS resolver is busy."]
    Busy,
    #[doc = r" The request could not be represented as an HTTP request."]
    RequestEncoding,
    #[doc = r" The credential cannot be represented as an HTTP header."]
    InvalidCredential,
    #[doc = r" Request or body transfer failed."]
    Transport,
    #[doc = r" The caller cancelled the request."]
    Cancelled,
    #[doc = r" The request deadline elapsed."]
    Timeout,
    #[doc = r" The response exceeded its byte limit."]
    ResponseTooLarge,
}

#[doc = r" Typed transport failure. Sources are retained for diagnosis; they may contain endpoint text and must not be shown to end users."]
#[non_exhaustive]
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[doc = r" The API root violates the endpoint policy."]
    #[error("API root violates the endpoint policy")]
    InvalidEndpoint,
    #[doc = r" An onion endpoint was configured without an explicit `SOCKS5h` Tor proxy."]
    #[error("onion endpoint requires an explicit SOCKS5h Tor proxy")]
    TorProxyRequired,
    #[doc = r" A resolved endpoint IP address violates the configured IP policy."]
    #[error("resolved endpoint IP address is disallowed by policy")]
    DisallowedAddress,
    #[doc = r" The supplied proxy URL is not a valid `SOCKS5h` proxy address."]
    #[error("proxy URL must use socks5h:// with a host, nonzero port, and no credentials or path")]
    InvalidProxy,
    #[doc = r" A URL could not be parsed or joined."]
    #[error("URL could not be parsed or joined")]
    Url(#[source] url::ParseError),
    #[doc = r" A request or body bound is zero or beyond its ceiling."]
    #[error("request limits are outside their bounds")]
    InvalidLimits,
    #[doc = r" A byte bound does not fit the platform word."]
    #[error("response bound does not fit the platform word")]
    BoundConversion(#[source] std::num::TryFromIntError),
    #[doc = r" The CA bundle was empty, oversized, or held no certificate."]
    #[error("certificate authority bundle is empty, oversized, or certificate-free")]
    InvalidCertificateAuthority,
    #[doc = r" The CA bundle was not valid PEM."]
    #[error("certificate authority bundle is not valid PEM")]
    CertificateParse(#[source] rustls::pki_types::pem::Error),
    #[doc = r" The trust store rejected a bundle certificate."]
    #[error("trust store rejected a bundle certificate")]
    CertificateRejected(#[source] rustls::Error),
    #[doc = r" The HTTP client rejected a bundle certificate."]
    #[error("HTTP client rejected a bundle certificate")]
    CertificateConvert(#[source] reqwest::Error),
    #[doc = r" The HTTP client could not be built."]
    #[error("HTTP client could not be built")]
    ClientBuild(#[source] reqwest::Error),
    #[doc = r" The client cache lock was poisoned."]
    #[error("HTTP client cache lock is poisoned")]
    CachePoisoned,
    #[doc = r" Bounded DNS resolution failed."]
    #[error("bounded DNS resolution failed")]
    Dns(#[source] clams_dns::Error),
    #[doc = r" The request could not be encoded."]
    #[error("request could not be encoded")]
    RequestEncoding(#[source] Box<dyn std::error::Error + Send + Sync>),
    #[doc = r" The credential cannot be represented as an HTTP header."]
    #[error("credential cannot be represented as an HTTP header")]
    Credential(#[source] Box<dyn std::error::Error + Send + Sync>),
    #[doc = r" Sending the request failed."]
    #[error("request transfer failed")]
    Send(#[source] reqwest::Error),
    #[doc = r" Reading the response body failed."]
    #[error("response body transfer failed")]
    BodyRead(#[source] std::io::Error),
    #[doc = r" The caller cancelled the request."]
    #[error("HTTP request cancelled")]
    Cancelled,
    #[doc = r" The request deadline elapsed."]
    #[error("request deadline elapsed")]
    Timeout,
    #[doc = r" The response exceeded its byte limit."]
    #[error("response exceeded its byte limit")]
    ResponseTooLarge,
}

impl Error {
    #[doc = r" Wrap a failure to encode a request."]
    #[must_use]
    pub fn encoding<E>(source: E) -> Self
    where
        E: std::error::Error + Send + Sync + 'static,
    {
        Self::RequestEncoding(Box::new(source))
    }

    #[doc = r" Wrap a credential that cannot be sent as an HTTP header."]
    #[must_use]
    pub fn credential<E>(source: E) -> Self
    where
        E: std::error::Error + Send + Sync + 'static,
    {
        Self::Credential(Box::new(source))
    }

    pub(crate) fn client_build(source: reqwest::Error) -> Self {
        Self::ClientBuild(source.without_url())
    }

    pub(crate) fn certificate_convert(source: reqwest::Error) -> Self {
        Self::CertificateConvert(source.without_url())
    }

    #[doc = r" Classify a request-send failure against the request deadline."]
    #[must_use]
    pub fn from_send(source: reqwest::Error, deadline: Instant) -> Self {
        let source = source.without_url();
        if source.is_timeout() || Instant::now() >= deadline {
            Self::Timeout
        } else if source.is_builder() {
            Self::encoding(source)
        } else {
            Self::Send(source)
        }
    }

    #[doc = r" Classify a body-read failure against the request deadline."]
    #[must_use]
    pub fn from_body(source: std::io::Error, deadline: Instant) -> Self {
        if source.kind() == std::io::ErrorKind::TimedOut
            || source
                .get_ref()
                .and_then(|inner| inner.downcast_ref::<reqwest::Error>())
                .is_some_and(reqwest::Error::is_timeout)
            || Instant::now() >= deadline
        {
            Self::Timeout
        } else {
            Self::BodyRead(strip_body_error_url(source))
        }
    }

    #[doc = "Reports whether the TLS stack rejected the server certificate while sending a request."]
    #[must_use]
    pub fn is_certificate_rejection(&self) -> bool {
        let Self::Send(source) = self else {
            return false;
        };
        let source: &dyn StdError = source;
        std::iter::successors(Some(source), |&error| {
            let inner = error
                .downcast_ref::<io::Error>()
                .and_then(io::Error::get_ref);
            inner
                .map(|inner| -> &dyn StdError { inner })
                .or_else(|| error.source())
        })
        .any(|error| {
            matches!(
                error.downcast_ref::<rustls::Error>(),
                Some(rustls::Error::InvalidCertificate(_))
            )
        })
    }

    #[doc = r" Reduce this failure to its closed, content-free classification."]
    #[must_use]
    pub const fn kind(&self) -> Kind {
        match self {
            Self::InvalidEndpoint | Self::Url(_) => Kind::InvalidEndpoint,
            Self::TorProxyRequired => Kind::TorProxyRequired,
            Self::DisallowedAddress => Kind::DisallowedAddress,
            Self::InvalidLimits | Self::BoundConversion(_) => Kind::InvalidLimits,
            Self::InvalidCertificateAuthority
            | Self::CertificateParse(_)
            | Self::CertificateRejected(_)
            | Self::CertificateConvert(_) => Kind::InvalidCertificateAuthority,
            Self::ClientBuild(_) | Self::CachePoisoned | Self::InvalidProxy => Kind::ClientSetup,
            Self::Dns(source) => dns_kind(*source),
            Self::RequestEncoding(_) => Kind::RequestEncoding,
            Self::Credential(_) => Kind::InvalidCredential,
            Self::Send(_) | Self::BodyRead(_) => Kind::Transport,
            Self::Cancelled => Kind::Cancelled,
            Self::Timeout => Kind::Timeout,
            Self::ResponseTooLarge => Kind::ResponseTooLarge,
        }
    }
}

fn strip_body_error_url(source: io::Error) -> io::Error {
    let has_reqwest_url = source
        .get_ref()
        .and_then(|inner| inner.downcast_ref::<reqwest::Error>())
        .is_some_and(|error| error.url().is_some());
    if !has_reqwest_url {
        return source;
    }
    let kind = source.kind();
    match source.into_inner() {
        Some(inner) => match inner.downcast::<reqwest::Error>() {
            Ok(reqwest_error) => io::Error::new(kind, reqwest_error.without_url()),
            Err(other) => io::Error::new(kind, other),
        },
        None => io::Error::from(kind),
    }
}

const fn dns_kind(error: clams_dns::Error) -> Kind {
    match error {
        clams_dns::Error::Expired => Kind::Timeout,
        clams_dns::Error::Busy => Kind::Busy,
        clams_dns::Error::OnionAddressBlocked => Kind::TorProxyRequired,
        clams_dns::Error::InvalidInput
        | clams_dns::Error::TooManyAddresses
        | clams_dns::Error::Startup
        | clams_dns::Error::Lookup
        | clams_dns::Error::Unavailable
        | _ => Kind::DnsResolution,
    }
}

