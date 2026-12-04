#![doc = r" Validated LND REST endpoint and request limits."]
use std::{fmt, time::Duration};

use clams_http::{ApiRoot, Ceiling, Cleartext};

use crate::transport::Error;

pub use clams_http::Trust;

#[doc = r" A user-selected LND REST API root. Debug output never exposes its contents."]
#[derive(Clone)]
pub struct Endpoint(pub(crate) ApiRoot);

impl Endpoint {
    #[doc = r" Validate an HTTPS API root, or a cleartext HTTP root for a `.onion` service."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects credentials, queries, fragments, missing hosts, and every"]
    #[doc = r" scheme other than HTTPS (or HTTP for `.onion` hosts)."]
    pub fn parse(value: &str) -> Result<Self, Error> {
        let root = ApiRoot::parse(value, Cleartext::LoopbackOrOnion)?;
        let url = root.join("")?;
        if url.scheme() == "http" && !url.host_str().is_some_and(crate::is_onion_host) {
            return Err(Error::InvalidEndpoint);
        }
        Ok(Self(root))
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
    #[doc = r" Rejects zero limits or a body bound beyond the source fetch"]
    #[doc = r" record ceiling."]
    pub fn new(timeout: Duration, max_response_bytes: usize) -> Result<Self, Error> {
        let ceiling = Ceiling {
            max_timeout: None,
            max_response_bytes: crate::MAX_RESPONSE_BYTES,
        };
        Ok(Self(clams_http::Limits::new(
            timeout,
            max_response_bytes,
            ceiling,
        )?))
    }
}
