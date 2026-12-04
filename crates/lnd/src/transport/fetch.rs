#![doc = r" LND REST fetch entry points with and without a caller deadline."]
use std::time::Instant;

use clams_http::ensure_unexpired;
use clams_source::lnd_rest::Request;

use super::request::RequestSpec;
use super::{Client, Error, Response};

impl Client {
    #[doc = "Routes onion requests through an explicit `SOCKS5h` proxy; clearnet requests connect directly."]
    #[doc = "# Errors"]
    #[doc = "Returns a client-setup error if the HTTP library rejects the validated proxy address."]
    pub fn with_proxy(
        mut self,
        proxy: Option<&clams_source::proxy::TorProxy>,
    ) -> Result<Self, Error> {
        let proxy_url = proxy.map(clams_source::proxy::TorProxy::url);
        self.fetcher.set_socks5h_proxy(proxy_url.as_deref())?;
        Ok(self)
    }

    #[doc = r" Fetch one closed read-only request without interpreting status or body."]
    #[doc = r""]
    #[doc = r" Non-2xx responses are returned for archival. Over-limit or interrupted"]
    #[doc = r" bodies are never returned as complete evidence."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns a redacted DNS, busy, construction, transport, timeout, or size failure."]
    pub fn fetch(&self, request: &Request) -> Result<Response, Error> {
        self.fetch_at(request, None)
    }

    #[doc = r" Fetch before both the configured timeout and `deadline`."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the same redacted failures as [`Self::fetch`]."]
    pub fn fetch_until(&self, request: &Request, deadline: Instant) -> Result<Response, Error> {
        self.fetch_at(request, Some(deadline))
    }

    pub(super) fn fetch_at(
        &self,
        request: &Request,
        requested: Option<Instant>,
    ) -> Result<Response, Error> {
        let deadline = self.fetcher.deadline(requested)?;
        ensure_unexpired(deadline)?;
        let spec = RequestSpec::for_request(self.fetcher.root(), request)?;
        let reply = self.fetcher.execute(deadline, |http| {
            let mut builder = http.request(spec.method, spec.url);
            if let Some(body) = spec.body {
                builder = builder
                    .header("Content-Type", "application/json")
                    .body(body);
            }
            builder.header("Grpc-Metadata-macaroon", self.credential.header_value())
        })?;
        Ok(Response::new(*request, reply))
    }
}
