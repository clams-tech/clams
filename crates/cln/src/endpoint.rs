#![doc = r" Validated CLN REST endpoint and request limits."]
use std::{fmt, time::Duration};

use clams_http::{ApiRoot, Ceiling, Cleartext};

use crate::transport::Error;

pub use clams_http::Trust;

#[doc = r" A user-selected CLN REST API root. Debug output never exposes its contents."]
#[derive(Clone)]
pub struct Endpoint(pub(crate) ApiRoot);

impl Endpoint {
    #[doc = r" Validate an HTTPS API root, literal loopback HTTP root, or `.onion` HTTP root."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects credentials, queries, fragments, non-HTTP schemes, and cleartext"]
    #[doc = r" hosts other than a literal loopback IP address or `.onion` service."]
    pub fn parse(value: &str) -> Result<Self, Error> {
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
    #[doc = r" Rejects zero limits, an overflow-prone bound, or a body bound beyond the"]
    #[doc = r" provider's fetch-record ceiling."]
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

    pub(crate) const fn timeout(&self) -> Duration {
        self.0.timeout()
    }

    pub(crate) const fn max_response_bytes(&self) -> usize {
        self.0.max_response_bytes()
    }
}
