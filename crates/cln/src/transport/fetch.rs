#![doc = r" CLN REST fetch entry points with and without a caller deadline."]
use std::time::Instant;

use clams_http::ensure_unexpired;
use clams_source::cln_rest::Request;
use reqwest::header;

use super::{Client, Error, Response};

impl Client {
    #[doc = r" Fetch one closed read-only request without interpreting status or body."]
    #[doc = r""]
    #[doc = r" Non-2xx responses are returned for archival. Over-limit or interrupted"]
    #[doc = r" bodies are never returned as complete evidence."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns a redacted profile, encoding, DNS, busy, setup, transport, timeout, or response-size failure."]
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
        if !self.credential.permits(request) {
            return Err(Error::RequestProfileMismatch);
        }
        ensure_unexpired(deadline)?;
        let url = self
            .fetcher
            .root()
            .join(&format!("v1/{}", request.method()))?;
        let body =
            serde_json::to_vec(&request.parameters()).map_err(clams_http::Error::encoding)?;
        let mut rune = header::HeaderValue::from_str(self.credential.expose_for_rune_header())
            .map_err(clams_http::Error::encoding)?;
        rune.set_sensitive(true);
        let reply = self.fetcher.execute(deadline, |http| {
            http.post(url)
                .header(header::CONTENT_TYPE, "application/json")
                .header("rune", rune)
                .body(body)
        })?;
        Ok(Response::new(*request, reply))
    }
}
