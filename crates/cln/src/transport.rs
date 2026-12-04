#![doc = r" CLN REST client and its response type."]
use std::fmt;

use crate::{ClnRuneCredential, Endpoint, Limits, Trust};
use clams_http::Fetcher;
use clams_source::cln_rest::Request;

mod access;
mod error;
mod fetch;

pub use access::RestAccess;
pub use error::Error;

#[doc = r" Exact HTTP response evidence. Debug output omits its request and body."]
pub type Response = clams_http::Response<Request>;

#[doc = r" Reusable blocking client for one endpoint and validated read-only credential."]
pub struct Client {
    fetcher: Fetcher,
    credential: ClnRuneCredential,
}

impl fmt::Debug for Client {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.fetcher, formatter)
    }
}

impl Client {
    #[doc = "Routes onion requests through an explicit `SOCKS5h` proxy; clearnet requests connect directly."]
    #[doc = "# Errors"]
    #[doc = "Returns a client-setup error if the HTTP library rejects the validated proxy address."]
    pub fn with_proxy(
        mut self,
        proxy: Option<&clams_source::proxy::TorProxy>,
    ) -> Result<Self, Error> {
        let proxy_url = proxy.map(clams_source::proxy::TorProxy::url);
        self.fetcher = self.fetcher.with_socks5h_proxy(proxy_url.as_deref())?;
        Ok(self)
    }

    #[doc = r" Initialize transport for one explicit endpoint and validated rune."]
    #[doc = r""]
    #[doc = r" `AdditionalPem` extends the bundled Web PKI roots. It is suitable for a"]
    #[doc = r" private CLN REST CA without weakening hostname or certificate checks."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Validates bounded CA material without resolving or contacting the endpoint."]
    pub fn new(
        endpoint: Endpoint,
        credential: ClnRuneCredential,
        limits: Limits,
        trust: Trust<'_>,
    ) -> Result<Self, Error> {
        Ok(Self::from_access(RestAccess::new(
            endpoint, credential, limits, trust,
        )?))
    }

    #[doc = r" Consume validated local material into the existing lazy REST client."]
    #[doc = r""]
    #[doc = r" This only assembles client state. HTTP setup and DNS remain deferred to"]
    #[doc = r" the first fetch."]
    #[must_use]
    pub fn from_access(access: RestAccess) -> Self {
        Self {
            fetcher: access.setup.into_fetcher(),
            credential: access.credential,
        }
    }
}

