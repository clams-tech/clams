#![doc = "Validated SOCKS5 proxies whose targets are resolved by the proxy."]

use std::{fmt, num::NonZeroU16};
use url::{Host, Url};

#[doc = "A proxy host and nonzero port, without credentials or request paths."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TorProxy {
    host: Host<String>,
    port: NonZeroU16,
}

#[doc = "An invalid proxy URL or an unsupported proxy address shape."]
#[derive(Debug, thiserror::Error)]
pub enum TorProxyError {
    #[doc = "The address is not a URL authority."]
    #[error("Tor proxy URL is invalid: {0}; use HOST:PORT or socks5h://HOST:PORT")]
    Url(#[from] url::ParseError),
    #[doc = "Only a host, nonzero port and remote-DNS SOCKS5 scheme are supported."]
    #[error(
        "Tor proxy must be HOST:PORT or socks5h://HOST:PORT, with a nonzero port and no credentials, path, query or fragment"
    )]
    Address,
}

impl TorProxy {
    #[doc = "Returns the validated remote-DNS SOCKS URL for HTTP transport adapters."]
    #[doc = "# Errors"]
    #[doc = "Returns an encoding error if the URL parser rejects the address."]
    pub fn url(&self) -> Result<Url, url::ParseError> {
        Url::parse(&self.to_string())
    }

    #[doc = "Returns the proxy host without URI brackets around an IPv6 address."]
    #[must_use]
    pub fn host(&self) -> String {
        match &self.host {
            Host::Domain(host) => host.clone(),
            Host::Ipv4(host) => host.to_string(),
            Host::Ipv6(host) => host.to_string(),
        }
    }

    #[doc = "Returns the configured nonzero proxy port."]
    #[must_use]
    pub const fn port(&self) -> u16 {
        self.port.get()
    }

    #[doc = "Parses a host and port, optionally prefixed with socks5h://, without contacting it."]
    #[doc = "# Errors"]
    #[doc = "Rejects malformed addresses, other schemes, credentials, paths and missing or zero ports."]
    pub fn parse(input: &str) -> Result<Self, TorProxyError> {
        let value = if input.contains("://") {
            input.to_owned()
        } else {
            format!("socks5h://{input}")
        };
        let url = Url::parse(&value)?;
        if url.scheme() != "socks5h"
            || !url.username().is_empty()
            || url.password().is_some()
            || !matches!(url.path(), "" | "/")
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err(TorProxyError::Address);
        }
        let host = url.host().ok_or(TorProxyError::Address)?.to_owned();
        let port = url
            .port()
            .and_then(NonZeroU16::new)
            .ok_or(TorProxyError::Address)?;
        Ok(Self { host, port })
    }
}

#[doc = "Whether a hostname belongs to the onion namespace and requires Tor routing."]
#[must_use]
pub fn is_onion(host: &str) -> bool {
    host.rsplit_once('.')
        .is_some_and(|(_, suffix)| suffix.eq_ignore_ascii_case("onion"))
}

impl fmt::Display for TorProxy {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "socks5h://{}:{}", self.host, self.port)
    }
}
