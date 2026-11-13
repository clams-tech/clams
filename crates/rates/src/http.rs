#![doc = r" Cancellable bounded HTTP client that fetches rate batches."]
use std::{
    io::Read,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use reqwest::{Url, blocking, redirect};

use crate::{
    batch::RateBatch,
    csv::{parse_archive, parse_recent},
    endpoint::{EndpointError, Endpoints},
    error::ParseError,
    plan::Request,
};

const CHUNK_BYTES: usize = 8192;

#[doc = "A cloneable cancellation flag shared between the caller and an in-flight fetch."]
#[derive(Clone, Debug, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    #[doc = "A flag that is not cancelled."]
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[doc = "Request cancellation. Fetches stop before the next request and between body chunks."]
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Release);
    }

    #[doc = "Whether cancellation was requested."]
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}

#[doc = "Finite per-request time and body bounds."]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    timeout: Duration,
    max_archive_bytes: usize,
    max_recent_bytes: usize,
}

impl Limits {
    #[doc = "Total timeout per request and the maximum body for archive and recent responses."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects zero limits and `usize::MAX`, which leaves no room to detect overflow."]
    pub const fn new(
        timeout: Duration,
        max_archive_bytes: usize,
        max_recent_bytes: usize,
    ) -> Result<Self, FetchError> {
        if timeout.is_zero()
            || max_archive_bytes == 0
            || max_archive_bytes == usize::MAX
            || max_recent_bytes == 0
            || max_recent_bytes == usize::MAX
        {
            return Err(FetchError::InvalidLimits);
        }
        Ok(Self {
            timeout,
            max_archive_bytes,
            max_recent_bytes,
        })
    }
}

#[doc = "Why one request failed. Messages never include URLs or response contents."]
#[derive(Debug, thiserror::Error)]
pub enum FetchError {
    #[doc = "Limits were zero or unbounded."]
    #[error("invalid request limits")]
    InvalidLimits,
    #[doc = "A byte limit does not fit the response length type."]
    #[error("byte limit exceeds the response length range")]
    LimitRange(#[source] std::num::TryFromIntError),
    #[doc = "The request could not be turned into a URL."]
    #[error(transparent)]
    Endpoint(#[from] EndpointError),
    #[doc = "Cancellation was requested."]
    #[error("rate request cancelled")]
    Cancelled,
    #[doc = "The request deadline elapsed."]
    #[error("rate request timed out")]
    Timeout,
    #[doc = "The bounded DNS worker was busy."]
    #[error("DNS resolver is busy")]
    Busy,
    #[doc = "DNS resolution failed."]
    #[error("DNS resolution failed")]
    DnsResolution,
    #[doc = "The HTTP client could not be built."]
    #[error("HTTP client setup failed")]
    ClientSetup(#[source] reqwest::Error),
    #[doc = "The transfer failed. The source never carries the request URL."]
    #[error("HTTP transport failed")]
    Transport(#[source] reqwest::Error),
    #[doc = "Reading the response body failed."]
    #[error("reading the response body failed")]
    Body(#[source] std::io::Error),
    #[doc = "The server answered with a non-success status."]
    #[error("server returned HTTP status {0}")]
    Status(u16),
    #[doc = "The body exceeded its byte limit."]
    #[error("response exceeds its byte limit")]
    TooLarge,
    #[doc = "The body was rejected by the strict parser."]
    #[error(transparent)]
    Parse(#[from] ParseError),
}

#[doc = "Synchronous, read-only rate client. Run it on a blocking thread, not an async executor."]
#[doc = ""]
#[doc = "Each fetch is a single GET with a total deadline, no redirects, no environment proxy, no"]
#[doc = "retries, no content decompression, and a body bounded even without `Content-Length`."]
#[doc = "The URL is derived only from the planned [`Request`], which carries no user data. The"]
#[doc = "server host is resolved and its HTTP client built on the first fetch, then reused so later"]
#[doc = "requests share its connections."]
#[derive(Clone, Debug)]
pub struct Client {
    endpoints: Endpoints,
    limits: Limits,
    http: OnceLock<blocking::Client>,
}

impl Client {
    #[doc = "A client for the given sources and bounds. Performs no network work."]
    #[must_use]
    pub const fn new(endpoints: Endpoints, limits: Limits) -> Self {
        Self {
            endpoints,
            limits,
            http: OnceLock::new(),
        }
    }

    fn http(&self, url: &Url, deadline: Instant) -> Result<&blocking::Client, FetchError> {
        if let Some(http) = self.http.get() {
            return Ok(http);
        }
        let built = build_http(url, deadline)?;
        Ok(self.http.get_or_init(|| built))
    }

    #[doc = "Perform one planned request and parse its response into a batch."]
    #[doc = ""]
    #[doc = "Cancellation is checked before the request and between body chunks. A request blocked"]
    #[doc = "in connect, TLS, or header wait ends at the timeout rather than at cancellation."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns a redacted failure for transport, status, size, deadline, cancellation, or"]
    #[doc = "parse problems. Nothing is returned for partial or rejected payloads."]
    pub fn fetch(&self, request: &Request, cancel: &Cancel) -> Result<RateBatch, FetchError> {
        if cancel.is_cancelled() {
            return Err(FetchError::Cancelled);
        }
        let deadline = Instant::now()
            .checked_add(self.limits.timeout)
            .ok_or(FetchError::Timeout)?;
        match request {
            Request::Archive(archive) => {
                let url = self.endpoints.archive_url(archive.pair())?;
                let body = get(
                    self.http(&url, deadline)?,
                    &url,
                    self.limits.max_archive_bytes,
                    deadline,
                    cancel,
                )?;
                Ok(parse_archive(
                    archive.pair(),
                    &body,
                    self.limits.max_archive_bytes,
                )?)
            }
            Request::Recent(recent) => {
                let url = self.endpoints.recent_url(recent)?;
                let body = get(
                    self.http(&url, deadline)?,
                    &url,
                    self.limits.max_recent_bytes,
                    deadline,
                    cancel,
                )?;
                Ok(parse_recent(recent, &body, self.limits.max_recent_bytes)?)
            }
        }
    }
}

fn build_http(url: &Url, deadline: Instant) -> Result<blocking::Client, FetchError> {
    let host = url.host_str().ok_or(EndpointError::Invalid)?;
    let port = url.port_or_known_default().ok_or(EndpointError::Invalid)?;
    let bare_host = host.trim_start_matches('[').trim_end_matches(']');
    let addresses = clams_dns::resolve_all(bare_host, port, deadline).map_err(map_dns_error)?;
    blocking::Client::builder()
        .redirect(redirect::Policy::none())
        .no_proxy()
        .no_gzip()
        .no_brotli()
        .no_deflate()
        .no_zstd()
        .retry(reqwest::retry::never())
        .resolve_to_addrs(host, &addresses)
        .build()
        .map_err(|error| FetchError::ClientSetup(error.without_url()))
}

fn get(
    http: &blocking::Client,
    url: &Url,
    max_bytes: usize,
    deadline: Instant,
    cancel: &Cancel,
) -> Result<Vec<u8>, FetchError> {
    let response = http
        .get(url.clone())
        .timeout(remaining(deadline)?)
        .send()
        .map_err(|error| map_transport_error(error, deadline))?;
    if !response.status().is_success() {
        return Err(FetchError::Status(response.status().as_u16()));
    }
    read_bounded(response, max_bytes, deadline, cancel)
}

fn read_bounded(
    mut response: blocking::Response,
    max_bytes: usize,
    deadline: Instant,
    cancel: &Cancel,
) -> Result<Vec<u8>, FetchError> {
    let max_length = u64::try_from(max_bytes).map_err(FetchError::LimitRange)?;
    if response
        .content_length()
        .is_some_and(|length| length > max_length)
    {
        return Err(FetchError::TooLarge);
    }
    let mut body = Vec::new();
    let mut chunk = [0_u8; CHUNK_BYTES];
    loop {
        if cancel.is_cancelled() {
            return Err(FetchError::Cancelled);
        }
        remaining(deadline)?;
        let read = response
            .read(&mut chunk)
            .map_err(|error| map_body_error(error, deadline))?;
        if read == 0 {
            return Ok(body);
        }
        body.extend(chunk.iter().take(read));
        if body.len() > max_bytes {
            return Err(FetchError::TooLarge);
        }
    }
}

fn remaining(deadline: Instant) -> Result<Duration, FetchError> {
    let duration = deadline.saturating_duration_since(Instant::now());
    if duration.is_zero() {
        Err(FetchError::Timeout)
    } else {
        Ok(duration)
    }
}

const fn map_dns_error(error: clams_dns::Error) -> FetchError {
    match error {
        clams_dns::Error::Expired => FetchError::Timeout,
        clams_dns::Error::Busy => FetchError::Busy,
        clams_dns::Error::InvalidInput
        | clams_dns::Error::TooManyAddresses
        | clams_dns::Error::Startup
        | clams_dns::Error::Lookup
        | clams_dns::Error::Unavailable => FetchError::DnsResolution,
    }
}

fn map_transport_error(error: reqwest::Error, deadline: Instant) -> FetchError {
    if error.is_timeout() || Instant::now() >= deadline {
        FetchError::Timeout
    } else {
        FetchError::Transport(error.without_url())
    }
}

fn map_body_error(error: std::io::Error, deadline: Instant) -> FetchError {
    if error.kind() == std::io::ErrorKind::TimedOut || Instant::now() >= deadline {
        FetchError::Timeout
    } else {
        FetchError::Body(error)
    }
}
