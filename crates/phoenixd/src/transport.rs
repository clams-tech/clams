#![doc = r" phoenixd HTTP client and its response type."]
use std::fmt;

use crate::{AssertedLimitedAccessCredential, Endpoint, Limits, Request, Trust};
use clams_http::Fetcher;

mod access;
mod error;
mod fetch;

pub use access::ClientAccess;
pub use error::Error;

#[doc = r" Exact HTTP response evidence. Debug output omits its request and body."]
pub type Response = clams_http::Response<Request>;

#[doc = r" Reusable blocking client for one endpoint and asserted limited credential."]
pub struct Client {
    fetcher: Fetcher,
    credential: AssertedLimitedAccessCredential,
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
        self.fetcher = self.fetcher.with_proxy(proxy)?;
        Ok(self)
    }

    #[doc = r" Initialize transport for one explicit endpoint and credential assertion."]
    #[doc = r""]
    #[doc = r" `AdditionalPem` extends the bundled Web PKI roots without weakening"]
    #[doc = r" hostname or certificate checks."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Validates bounded CA material without resolving or contacting the endpoint."]
    pub fn new(
        endpoint: Endpoint,
        credential: AssertedLimitedAccessCredential,
        limits: Limits,
        trust: Trust<'_>,
    ) -> Result<Self, Error> {
        Ok(Self::from_access(ClientAccess::new(
            endpoint, credential, limits, trust,
        )?))
    }

    #[doc = r" Consume validated local material into the existing lazy HTTP client."]
    #[doc = r""]
    #[doc = r" This only assembles client state. HTTP setup and DNS remain deferred to"]
    #[doc = r" the first fetch."]
    #[must_use]
    pub fn from_access(access: ClientAccess) -> Self {
        Self {
            fetcher: access.setup.into_fetcher(),
            credential: access.credential,
        }
    }
}

