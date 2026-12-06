#![doc = r" Rates server root and the request paths built from it."]
use std::net::{IpAddr, SocketAddr};

use clams_http::{ApiRoot, Cleartext};

use crate::{pair::CurrencyPair, plan::RecentRequest};

#[doc = "The public Clams exchange-rate server."]
pub const CLAMS_RATES_ROOT: &str = "https://exchange-rates.clams.tech/";
const MAX_ROOT_BYTES: usize = 2048;

#[doc = "Endpoint validation and URL construction failures."]
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum EndpointError {
    #[doc = "A root was not an HTTPS, `.onion` HTTP, or literal-loopback HTTP URL without credentials, query, or fragment."]
    #[error("invalid rates endpoint")]
    Invalid,
    #[doc = "A root or path could not be parsed or joined as a URL."]
    #[error("rates endpoint is not a valid URL")]
    Url(String),
}

#[doc = "The exchange-rate server a client reads from."]
#[non_exhaustive]
#[derive(Clone, Debug)]
pub struct Endpoints {
    root: ApiRoot,
    literal_loopback_http: bool,
}

impl Endpoints {
    #[doc = "Validate a server root."]
    #[doc = ""]
    #[doc = "It must be an HTTPS URL, HTTP to a literal loopback address, or HTTP to a `.onion`"]
    #[doc = "hidden service, with no credentials, query, or fragment, and at most 2048 bytes. A"]
    #[doc = "missing trailing slash is added. The API lives under `<root>/v1/`."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns [`EndpointError`] for a rejected root."]
    pub fn new(root: &str) -> Result<Self, EndpointError> {
        if root.len() > MAX_ROOT_BYTES {
            return Err(EndpointError::Invalid);
        }
        let parsed = ApiRoot::parse(root, Cleartext::LoopbackOrOnion).map_err(|error| {
            if let clams_http::Error::Url(source) = error {
                EndpointError::Url(source.to_string())
            } else {
                EndpointError::Invalid
            }
        })?;
        Ok(Self {
            root: parsed,
            literal_loopback_http: is_literal_loopback_http(root),
        })
    }

    #[doc = "The public Clams server, [`CLAMS_RATES_ROOT`]."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Cannot fail for the built-in root; the signature keeps the one validating constructor."]
    pub fn clams() -> Result<Self, EndpointError> {
        Self::new(CLAMS_RATES_ROOT)
    }

    pub(crate) const fn api_root(&self) -> &ApiRoot {
        &self.root
    }

    pub(crate) const fn is_literal_loopback_http(&self) -> bool {
        self.literal_loopback_http
    }

    pub(crate) fn archive_path(pair: &CurrencyPair) -> String {
        format!("v1/archive/{pair}.csv")
    }

    pub(crate) fn recent_path(request: &RecentRequest) -> String {
        format!(
            "v1/recent/{}?from={}&to={}",
            request.pair(),
            request.start().unix_seconds(),
            request.end().unix_seconds()
        )
    }

    pub(crate) fn current_path(pair: &CurrencyPair) -> String {
        format!("v1/current/{pair}")
    }
}

fn is_literal_loopback_http(root: &str) -> bool {
    let Some(rest) = root.strip_prefix("http://") else {
        return false;
    };
    let authority = rest.split('/').next().unwrap_or(rest);
    if let Ok(socket) = authority.parse::<SocketAddr>() {
        return socket.ip().is_loopback();
    }
    let bare = authority
        .strip_prefix('[')
        .and_then(|inner| inner.strip_suffix(']'))
        .unwrap_or(authority);
    let Ok(ip) = bare.parse::<IpAddr>() else {
        return false;
    };
    ip.is_loopback()
}
