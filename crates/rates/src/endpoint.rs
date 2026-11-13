#![doc = r" Rates server root and the request URLs built from it."]
use reqwest::Url;
use url::Host;

use crate::{pair::CurrencyPair, plan::RecentRequest};

#[doc = "The public Clams exchange-rate server."]
pub const CLAMS_RATES_ROOT: &str = "https://exchange-rates.clams.tech/";
const MAX_ROOT_BYTES: usize = 2048;

#[doc = "Endpoint validation and URL construction failures."]
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum EndpointError {
    #[doc = "A root was not an HTTPS or literal-loopback HTTP URL without credentials, query, or fragment."]
    #[error("invalid rates endpoint")]
    Invalid,
    #[doc = "A root or path could not be parsed or joined as a URL."]
    #[error("rates endpoint is not a valid URL")]
    Url(#[source] <Url as std::str::FromStr>::Err),
}

#[doc = "The exchange-rate server a client reads from."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoints {
    root: Url,
}

impl Endpoints {
    #[doc = "Validate a server root."]
    #[doc = ""]
    #[doc = "It must be an HTTPS URL, or HTTP to a literal loopback address, with no credentials,"]
    #[doc = "query, or fragment, and at most 2048 bytes. A missing trailing slash is added. The API"]
    #[doc = "lives under `<root>/v1/`."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns [`EndpointError`] for a rejected root."]
    pub fn new(root: &str) -> Result<Self, EndpointError> {
        Ok(Self {
            root: parse_root(root)?,
        })
    }

    #[doc = "The public Clams server, [`CLAMS_RATES_ROOT`]."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Cannot fail for the built-in root; the signature keeps the one validating constructor."]
    pub fn clams() -> Result<Self, EndpointError> {
        Self::new(CLAMS_RATES_ROOT)
    }

    pub(crate) fn archive_url(&self, pair: &CurrencyPair) -> Result<Url, EndpointError> {
        self.root
            .join(&format!("v1/archive/{pair}.csv"))
            .map_err(EndpointError::Url)
    }

    pub(crate) fn recent_url(&self, request: &RecentRequest) -> Result<Url, EndpointError> {
        let mut url = self
            .root
            .join(&format!("v1/recent/{}", request.pair()))
            .map_err(EndpointError::Url)?;
        url.query_pairs_mut()
            .append_pair("from", &request.start().unix_seconds().to_string())
            .append_pair("to", &request.end().unix_seconds().to_string());
        Ok(url)
    }
}

fn parse_root(value: &str) -> Result<Url, EndpointError> {
    if value.len() > MAX_ROOT_BYTES {
        return Err(EndpointError::Invalid);
    }
    let mut url = Url::parse(value).map_err(EndpointError::Url)?;
    let secure_scheme = url.scheme() == "https" || (url.scheme() == "http" && is_loopback(&url));
    let bare = url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none();
    if !secure_scheme || !bare {
        return Err(EndpointError::Invalid);
    }
    if !url.path().ends_with('/') {
        let path = format!("{}/", url.path());
        url.set_path(&path);
    }
    Ok(url)
}

fn is_loopback(url: &Url) -> bool {
    match url.host() {
        Some(Host::Ipv4(address)) => address.is_loopback(),
        Some(Host::Ipv6(address)) => address.is_loopback(),
        Some(Host::Domain(_)) | None => false,
    }
}
