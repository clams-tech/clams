#![doc = r" Explicit, bounded, read-only Esplora HTTP fetch."]
#![doc = r""]
#![doc = r" This synchronous adapter returns HTTP evidence before semantic decoding."]
#![doc = r" Call it from a synchronous thread, never directly from an async executor."]

use std::{fmt, time::Instant};

use clams_http::{ApiRoot, Cleartext, Fetcher, Tls};
use clams_source::esplora::{EsploraEndpoint, EsploraEndpointError, Request};

mod error;
mod limits;

pub use error::Error;
pub use limits::Limits;

#[cfg(feature = "liquid")]
mod liquid;
#[cfg(feature = "liquid")]
pub use liquid::LiquidResponse;

#[doc = r" Exact HTTP response evidence. Bodies and request identifiers are redacted in Debug."]
pub type Response = clams_http::Response<Request>;

#[doc = r" A user-selected HTTP(S) API root. Debug output never exposes its contents."]
#[derive(Clone)]
pub struct Endpoint(ApiRoot);

impl Endpoint {
    #[doc = r" Validate HTTPS, or HTTP to a literal loopback IP or an onion target."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects inputs disallowed by the source endpoint contract, including"]
    #[doc = r" unsafe schemes, credentials, queries, fragments, and unbounded roots."]
    pub fn parse(value: &str) -> Result<Self, Error> {
        let endpoint = match EsploraEndpoint::parse(value) {
            Ok(endpoint) => endpoint,
            Err(EsploraEndpointError::InvalidEndpoint(_)) => return Err(Error::InvalidEndpoint),
        };
        Ok(Self(ApiRoot::parse(
            endpoint.as_str(),
            Cleartext::LoopbackOrOnion,
        )?))
    }
}

impl fmt::Debug for Endpoint {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.0, formatter)
    }
}

#[doc = r" Lazy blocking client with a lifetime-pinned address set and no redirects,"]
#[doc = r" environment proxies, or retries. Threads may share one client and fetch concurrently."]
pub struct Client {
    fetcher: Box<Fetcher>,
}

impl fmt::Debug for Client {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.fetcher, formatter)
    }
}

impl Client {
    #[doc = "Routes onion requests through an explicit proxy; clearnet requests connect directly."]
    #[doc = "# Errors"]
    #[doc = "Returns a client-setup error if the HTTP library rejects the validated proxy address."]
    pub fn with_proxy(
        mut self,
        proxy: Option<&clams_source::proxy::TorProxy>,
    ) -> Result<Self, Error> {
        let proxy = proxy
            .map(clams_source::proxy::TorProxy::url)
            .transpose()
            .map_err(clams_http::Error::Url)?;
        self.fetcher = Box::new(self.fetcher.with_proxy(proxy)?);
        Ok(self)
    }

    #[doc = r" Store one explicitly configured endpoint and finite request limits."]
    #[doc = r""]
    #[doc = r" HTTP initialization and bounded DNS happen lazily on the first fetch."]
    #[doc = r" The constructor performs no DNS lookup or network request."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" The result is retained for API compatibility; construction currently cannot fail."]
    pub fn new(endpoint: Endpoint, limits: Limits) -> Result<Self, Error> {
        Ok(Self::new_with_tls(endpoint, limits, Tls::WebPki))
    }

    #[doc = "Builds a client with supplied trust material for this endpoint, without network I/O."]
    #[must_use]
    pub fn new_with_tls(endpoint: Endpoint, limits: Limits, tls: Tls) -> Self {
        Self {
            fetcher: Box::new(Fetcher::new(endpoint.0, limits.0, tls)),
        }
    }

    #[doc = r" Fetch one read-only request without interpreting its status or payload."]
    #[doc = r""]
    #[doc = r" Non-2xx responses are returned for archival, not converted into errors."]
    #[doc = r" Over-limit or interrupted bodies are not returned as complete evidence."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns a redacted DNS, busy, setup, transport, timeout, or response-size failure."]
    pub fn fetch(&self, request: &Request) -> Result<Response, Error> {
        let reply = self.get(&request.path(), None)?;
        Ok(Response::new(request.clone(), reply))
    }

    #[doc = r" Fetch one request before both the configured timeout and `deadline`."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the same redacted failures as [`Self::fetch`]."]
    pub fn fetch_until(&self, request: &Request, deadline: Instant) -> Result<Response, Error> {
        let reply = self.get(&request.path(), Some(deadline))?;
        Ok(Response::new(request.clone(), reply))
    }

    pub(crate) fn get(
        &self,
        path: &str,
        requested: Option<Instant>,
    ) -> Result<clams_http::Reply, Error> {
        let deadline = self.fetcher.deadline(requested)?;
        clams_http::ensure_unexpired(deadline)?;
        let url = self.fetcher.root().join(path.trim_start_matches('/'))?;
        Ok(self.fetcher.execute(deadline, |http| http.get(url))?)
    }
}
