#![doc = r" The bounds one plugin call runs under: wall time, memory and each HTTP request's deadline and response bytes."]

use std::time::Duration;

use clams_http::{Ceiling, Limits};

#[doc = r" Longest a production plugin call may run, including its HTTP requests."]
pub const MAX_CALL_WALL_TIME: Duration = Duration::from_secs(300);
#[doc = r" Most linear memory a production plugin may hold across all its memories."]
pub const MAX_MEMORY_BYTES: usize = 256 * 1024 * 1024;
#[doc = r" Longest a production plugin HTTP request may take."]
pub const MAX_REQUEST_TIMEOUT: Duration = Duration::from_secs(60);
#[doc = r" Largest HTTP response body a production plugin may receive."]
pub const MAX_RESPONSE_BYTES: usize = 16 * 1024 * 1024;
#[doc = r" Most table elements a plugin may hold across all its tables."]
pub const MAX_TABLE_ELEMENTS: usize = 100_000;
#[doc = r" Largest HTTP request body a plugin may send in one request."]
pub const MAX_REQUEST_BODY_BYTES: usize = 1024 * 1024;
#[doc = r" Largest plugin component file."]
pub const MAX_COMPONENT_BYTES: usize = 64 * 1024 * 1024;

#[doc = r" The ceiling of [`HostLimits::http`]."]
pub const HTTP_CEILING: Ceiling = Ceiling {
    max_timeout: Some(MAX_REQUEST_TIMEOUT),
    max_response_bytes: MAX_RESPONSE_BYTES,
};

#[doc = r" Bounds for every call into one plugin."]
#[derive(Clone, Copy, Debug)]
pub struct HostLimits {
    wall_time: Duration,
    memory_bytes: usize,
    http: Limits,
}

#[doc = r" Bounds outside their ceilings."]
#[non_exhaustive]
#[derive(Debug, thiserror::Error)]
pub enum LimitsError {
    #[doc = r" The wall time is zero or above [`MAX_CALL_WALL_TIME`]."]
    #[error("a plugin call's wall time must be between 1 ms and {} seconds", MAX_CALL_WALL_TIME.as_secs())]
    WallTime,
    #[doc = r" The memory bound is zero or above [`MAX_MEMORY_BYTES`]."]
    #[error("a plugin's memory bound must be between 1 and {MAX_MEMORY_BYTES} bytes")]
    Memory,
    #[doc = r" The HTTP bounds are outside [`HTTP_CEILING`]."]
    #[error("a plugin's HTTP bounds are outside their ceiling")]
    Http(#[source] clams_http::Error),
}

impl HostLimits {
    #[doc = r" The production bounds: each at its ceiling."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Never fails for the built-in ceilings; returns [`LimitsError`] if they become inconsistent."]
    pub fn production() -> Result<Self, LimitsError> {
        Self::new(
            MAX_CALL_WALL_TIME,
            MAX_MEMORY_BYTES,
            MAX_REQUEST_TIMEOUT,
            MAX_RESPONSE_BYTES,
        )
    }

    #[doc = r" Bounds tighter than production, each within its ceiling."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`LimitsError`] for a zero bound or one above its ceiling."]
    pub fn new(
        wall_time: Duration,
        memory_bytes: usize,
        request_timeout: Duration,
        response_bytes: usize,
    ) -> Result<Self, LimitsError> {
        if wall_time.as_millis() == 0 || wall_time > MAX_CALL_WALL_TIME {
            return Err(LimitsError::WallTime);
        }
        if memory_bytes == 0 || memory_bytes > MAX_MEMORY_BYTES {
            return Err(LimitsError::Memory);
        }
        let http = Limits::new(request_timeout, response_bytes, HTTP_CEILING)
            .map_err(LimitsError::Http)?;
        Ok(Self {
            wall_time,
            memory_bytes,
            http,
        })
    }

    #[doc = r" Longest one call may run."]
    #[must_use]
    pub const fn wall_time(&self) -> Duration {
        self.wall_time
    }

    #[doc = r" Largest memory the plugin may grow to."]
    #[must_use]
    pub const fn memory_bytes(&self) -> usize {
        self.memory_bytes
    }

    #[doc = r" Each HTTP request's timeout and response-byte bound."]
    #[must_use]
    pub const fn http(&self) -> Limits {
        self.http
    }
}
