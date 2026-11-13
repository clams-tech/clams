#![doc = r" Validated phoenixd endpoint and request limits."]
use std::{fmt, time::Duration};

use clams_http::{ApiRoot, Ceiling, Cleartext};

use crate::Error;

pub use clams_http::Trust;

#[doc = r" A user-selected Phoenixd HTTP API root. Debug output hides its contents."]
#[derive(Clone)]
pub struct Endpoint(pub(crate) ApiRoot);

impl Endpoint {
    #[doc = r" Validate HTTPS, or HTTP to a literal loopback IP or an onion target."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects credentials, queries, fragments, non-HTTP schemes, and cleartext"]
    #[doc = r" hosts other than literal loopback IPs or onion targets, or input beyond"]
    #[doc = r" [`crate::MAX_ENDPOINT_BYTES`]."]
    pub fn parse(value: &str) -> Result<Self, Error> {
        if value.len() > crate::MAX_ENDPOINT_BYTES {
            return Err(Error::InvalidEndpoint);
        }
        Ok(Self(ApiRoot::parse(value, Cleartext::LoopbackOrOnion)?))
    }
}

impl fmt::Debug for Endpoint {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Endpoint([redacted])")
    }
}

#[doc = r" Finite per-request time and response-body bounds."]
#[derive(Clone, Copy, Debug)]
pub struct Limits(pub(crate) clams_http::Limits);

impl Limits {
    #[doc = r" Set the total request timeout and maximum retained body length."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects zero limits, a timeout beyond [`crate::MAX_REQUEST_TIMEOUT`],"]
    #[doc = r" or a body bound beyond the fetch ceiling."]
    pub fn new(timeout: Duration, max_response_bytes: usize) -> Result<Self, Error> {
        let ceiling = Ceiling {
            max_timeout: Some(crate::MAX_REQUEST_TIMEOUT),
            max_response_bytes: crate::MAX_RESPONSE_BYTES,
        };
        Ok(Self(clams_http::Limits::new(
            timeout,
            max_response_bytes,
            ceiling,
        )?))
    }
}
