#![doc = r" Validated API root URL and its cleartext policy."]
use std::{fmt, time::Duration};

use reqwest::Url;
use url::Host;

use crate::Error;

#[doc = r" Whether an API root may use cleartext HTTP."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cleartext {
    #[doc = r" HTTPS only."]
    Never,
    #[doc = r" HTTPS, or HTTP to a literal loopback IP address."]
    LiteralLoopback,
    #[doc = "HTTPS, or HTTP to a literal loopback IP or an onion host requiring a proxy."]
    LoopbackOrOnion,
}

#[doc = r" A user-selected API root. Debug output never exposes its contents."]
#[derive(Clone)]
pub struct ApiRoot(Url);

impl ApiRoot {
    #[doc = r" Validate an API root and normalize its path to end in `/`."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects unparsable input, credentials, queries, fragments, missing"]
    #[doc = r" hosts, and every scheme or cleartext host the policy does not admit."]
    pub fn parse(value: &str, cleartext: Cleartext) -> Result<Self, Error> {
        let mut url = Url::parse(value).map_err(Error::Url)?;
        let host = url.host().ok_or(Error::InvalidEndpoint)?;
        let safe_scheme = match (url.scheme(), cleartext) {
            ("https", _) => true,
            ("http", Cleartext::LiteralLoopback | Cleartext::LoopbackOrOnion) => match host {
                Host::Ipv4(address) => address.is_loopback(),
                Host::Ipv6(address) => address.is_loopback(),
                Host::Domain(host) => cleartext == Cleartext::LoopbackOrOnion && is_onion(host),
            },
            _ => false,
        };
        if !safe_scheme
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err(Error::InvalidEndpoint);
        }
        if !url.path().ends_with('/') {
            let path = format!("{}/", url.path());
            url.set_path(&path);
        }
        Ok(Self(url))
    }

    #[doc = r" Join a relative request path onto this root."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects a path that does not form a valid URL."]
    pub fn join(&self, path: &str) -> Result<Url, Error> {
        self.0.join(path).map_err(Error::Url)
    }

    pub(crate) fn matches_url(&self, url: &Url) -> bool {
        url.scheme() == self.0.scheme()
            && url.host_str() == self.0.host_str()
            && url.port_or_known_default() == self.0.port_or_known_default()
    }

    pub(crate) fn target(&self) -> Result<Target<'_>, Error> {
        let host = self.0.host_str().ok_or(Error::InvalidEndpoint)?;
        let port = self
            .0
            .port_or_known_default()
            .filter(|port| *port != 0)
            .ok_or(Error::InvalidEndpoint)?;
        Ok(Target {
            host,
            dns_host: unbracketed(host),
            port,
        })
    }
}

impl fmt::Debug for ApiRoot {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("ApiRoot([redacted])")
    }
}

pub(crate) struct Target<'a> {
    pub(crate) host: &'a str,
    pub(crate) dns_host: &'a str,
    pub(crate) port: u16,
}

fn unbracketed(host: &str) -> &str {
    host.strip_prefix('[')
        .and_then(|value| value.strip_suffix(']'))
        .unwrap_or(host)
}

#[doc = r" Upper bounds a transport admits for its request limits."]
#[derive(Clone, Copy, Debug)]
pub struct Ceiling {
    #[doc = r" Longest accepted request timeout, when the transport bounds it."]
    pub max_timeout: Option<Duration>,
    #[doc = r" Largest accepted retained response body."]
    pub max_response_bytes: usize,
}

#[doc = r" Finite per-request time and response-body bounds."]
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    timeout: Duration,
    max_response_bytes: usize,
}

impl Limits {
    #[doc = r" Set the total request timeout and maximum retained body length."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects zero limits and values beyond the transport's `ceiling`."]
    pub fn new(
        timeout: Duration,
        max_response_bytes: usize,
        ceiling: Ceiling,
    ) -> Result<Self, Error> {
        if timeout.is_zero()
            || ceiling.max_timeout.is_some_and(|max| timeout > max)
            || max_response_bytes == 0
            || max_response_bytes > ceiling.max_response_bytes
        {
            return Err(Error::InvalidLimits);
        }
        Ok(Self {
            timeout,
            max_response_bytes,
        })
    }

    #[doc = r" Total request timeout."]
    #[must_use]
    pub const fn timeout(&self) -> Duration {
        self.timeout
    }

    #[doc = r" Maximum retained response body length."]
    #[must_use]
    pub const fn max_response_bytes(&self) -> usize {
        self.max_response_bytes
    }
}


pub(crate) fn is_onion(host: &str) -> bool {
    let normalized = host.trim_end_matches('.');
    normalized
        .rsplit_once('.')
        .is_some_and(|(_, suffix)| suffix.eq_ignore_ascii_case("onion"))
}
