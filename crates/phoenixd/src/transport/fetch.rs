#![doc = r" phoenixd fetch entry points with and without a caller deadline."]
use std::time::Instant;

use reqwest::header;

use super::{Client, Error, Response};
use crate::{PaymentPage, Request};

impl Client {
    #[doc = r" Fetch one closed read-only request without interpreting status or body."]
    #[doc = r""]
    #[doc = r" This performs exactly one GET. Non-2xx responses are retained for"]
    #[doc = r" evidence; over-limit or interrupted bodies are never returned complete."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns a redacted encoding, DNS, busy, setup, transport, timeout, or size failure."]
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
        let mut url = self.fetcher.root().join(request.path())?;
        let page = page(*request);
        url.query_pairs_mut()
            .append_pair("from", &page.from_millis().to_string())
            .append_pair("limit", &page.limit().to_string())
            .append_pair("offset", &page.offset().to_string())
            .append_pair("all", "false");
        let reply = self.fetcher.execute(deadline, |http| {
            http.get(url)
                .header(header::AUTHORIZATION, self.credential.authorization())
        })?;
        Ok(Response::new(*request, reply))
    }
}

const fn page(request: Request) -> PaymentPage {
    match request {
        Request::IncomingPayments(page) | Request::OutgoingPayments(page) => page,
    }
}
