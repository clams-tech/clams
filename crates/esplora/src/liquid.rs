#![doc = r" Liquid Esplora fetches on the shared client."]
use std::time::Instant;

use clams_source::liquid_esplora::Request;

use crate::{Client, Error};

#[doc = r" Exact Liquid HTTP evidence before semantic decoding."]
#[doc = r""]
#[doc = r" The request carries Elements identities. Debug omits its identifiers and"]
#[doc = r" body. A response does not establish transaction validity, ownership, chain"]
#[doc = r" inclusion, or complete wallet history."]
pub type LiquidResponse = clams_http::Response<Request>;

impl Client {
    #[doc = r" Fetch one typed Liquid request using this client's explicit HTTP limits."]
    #[doc = r""]
    #[doc = r" The same endpoint, timeout, byte bound, and redirect/proxy/compression"]
    #[doc = r" restrictions apply to Bitcoin and Liquid requests. The caller selects"]
    #[doc = r" the correct chain endpoint and retains evidence before decoding it."]
    #[doc = r" Non-success statuses are returned; incomplete or oversized bodies are"]
    #[doc = r" rejected. This blocking call belongs on a synchronous thread."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns a redacted transport, timeout, or response-size failure."]
    pub fn fetch_liquid(&self, request: &Request) -> Result<LiquidResponse, Error> {
        self.fetch_liquid_with_deadline(request, None)
    }

    #[doc = r" Fetch one Liquid request before both the configured timeout and `deadline`."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the same redacted failures as [`Self::fetch_liquid`]."]
    pub fn fetch_liquid_until(
        &self,
        request: &Request,
        deadline: Instant,
    ) -> Result<LiquidResponse, Error> {
        self.fetch_liquid_with_deadline(request, Some(deadline))
    }

    fn fetch_liquid_with_deadline(
        &self,
        request: &Request,
        requested: Option<Instant>,
    ) -> Result<LiquidResponse, Error> {
        let reply = self.get(&request.path(), requested)?;
        Ok(LiquidResponse::new(request.clone(), reply))
    }
}
