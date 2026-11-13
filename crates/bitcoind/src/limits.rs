#![doc = r" Validated timeout and response-size limits for the bitcoind client."]
use std::time::Duration;

use clams_http::Ceiling;

use super::Error;

const CEILING: Ceiling = Ceiling {
    max_timeout: None,
    max_response_bytes: usize::MAX - 1,
};

#[doc = r" Finite per-request time and response-body bounds."]
#[derive(Clone, Copy, Debug)]
pub struct Limits(pub(crate) clams_http::Limits);

impl Limits {
    #[doc = r" Set the total request timeout and maximum retained body length."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects zero limits and a body limit that cannot support one overflow byte."]
    pub fn new(timeout: Duration, max_response_bytes: usize) -> Result<Self, Error> {
        Ok(Self(clams_http::Limits::new(
            timeout,
            max_response_bytes,
            CEILING,
        )?))
    }
}
