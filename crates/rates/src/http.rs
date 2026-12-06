#![doc = r" Cancellable bounded HTTP client that fetches rate batches."]
use std::time::Duration;

use clams_http::{BodyEncoding, Ceiling, Fetcher, Kind, Reply, Tls};
use clams_ledger::CancellationToken;

use crate::{
    batch::RateBatch,
    csv::{parse_archive, parse_current, parse_recent},
    endpoint::{EndpointError, Endpoints},
    error::ParseError,
    plan::Request,
};

const MAX_ETAG_BYTES: usize = 256;

#[doc = "Finite per-request time and body bounds."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    http: clams_http::Limits,
    max_archive_bytes: usize,
    max_recent_bytes: usize,
}

impl PartialEq for Limits {
    fn eq(&self, other: &Self) -> bool {
        self.http.timeout() == other.http.timeout()
            && self.max_archive_bytes == other.max_archive_bytes
            && self.max_recent_bytes == other.max_recent_bytes
    }
}

impl Eq for Limits {}

impl Limits {
    #[doc = "Total timeout per request and the maximum body for archive and recent responses."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects zero limits and `usize::MAX`, which leaves no room to detect overflow."]
    pub fn new(
        timeout: Duration,
        max_archive_bytes: usize,
        max_recent_bytes: usize,
    ) -> Result<Self, FetchError> {
        if max_archive_bytes == 0
            || max_recent_bytes == 0
            || max_archive_bytes == usize::MAX
            || max_recent_bytes == usize::MAX
        {
            return Err(FetchError::InvalidLimits);
        }
        let max_bytes = max_archive_bytes.max(max_recent_bytes);
        let ceiling = Ceiling {
            max_timeout: None,
            max_response_bytes: max_bytes,
        };
        let http = clams_http::Limits::new(timeout, max_bytes, ceiling).map_err(map_http_error)?;
        Ok(Self {
            http,
            max_archive_bytes,
            max_recent_bytes,
        })
    }
}

#[doc = "Why one request failed. Messages never include URLs or response contents."]
#[non_exhaustive]
#[derive(Debug, thiserror::Error)]
pub enum FetchError {
    #[doc = "Limits were zero or unbounded."]
    #[error("invalid request limits")]
    InvalidLimits,
    #[doc = "An onion endpoint was configured without an explicit `SOCKS5h` Tor proxy."]
    #[error("onion endpoint requires an explicit SOCKS5h Tor proxy")]
    TorProxyRequired,
    #[doc = "The supplied proxy URL is not a valid `SOCKS5h` proxy address."]
    #[error("invalid SOCKS5h proxy URL")]
    InvalidProxy,
    #[doc = "A resolved endpoint IP address violates the configured IP policy."]
    #[error("resolved endpoint IP address is disallowed by policy")]
    DisallowedAddress,
    #[doc = "The request could not be turned into a URL."]
    #[error(transparent)]
    Endpoint(#[from] EndpointError),
    #[doc = "Cancellation was requested."]
    #[error("rate request cancelled")]
    Cancelled,
    #[doc = "The request deadline elapsed."]
    #[error("rate request timed out")]
    Timeout,
    #[doc = "The bounded DNS resolver is busy."]
    #[error("DNS resolver is busy")]
    Busy,
    #[doc = "DNS resolution failed."]
    #[error("DNS resolution failed")]
    DnsResolution,
    #[doc = "The HTTP client could not be built."]
    #[error("HTTP client setup failed")]
    ClientSetup(#[source] clams_http::Error),
    #[doc = "The transfer failed. The source never carries the request URL."]
    #[error("HTTP transport failed")]
    Transport(#[source] clams_http::Error),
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

#[doc = "Result of one rate fetch request."]
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FetchResult {
    #[doc = "The server returned rates, optionally tagged with an `ETag`."]
    Batch(RateBatch),
    #[doc = "The server answered `304 Not Modified`; the caller's cached copy remains current."]
    NotModified {
        #[doc = "Validator echoed by the `304` response, if present."]
        etag: Option<String>,
    },
}

#[doc = "Synchronous, read-only rate client. Run it on a blocking thread, not an async executor."]
#[doc = ""]
#[doc = "Each fetch is a single GET with a total deadline, no redirects, no environment proxy, no"]
#[doc = "retries, gzip/deflate body decoding, and a body bounded even without `Content-Length`."]
#[doc = "The URL is derived only from the planned [`Request`], which carries no user data. The"]
#[doc = "server host is resolved and its HTTP client built on the first fetch, then reused so later"]
#[doc = "requests share its connections."]
#[non_exhaustive]
#[derive(Debug)]
pub struct Client {
    endpoints: Endpoints,
    limits: Limits,
    fetcher: Fetcher,
}

impl Client {
    #[doc = "A client for the given sources and bounds. Performs no network work."]
    #[must_use]
    pub fn new(endpoints: Endpoints, limits: Limits) -> Self {
        let fetcher = Fetcher::new(endpoints.api_root().clone(), limits.http, Tls::WebPki)
            .with_body_encoding(BodyEncoding::Decoded);
        let fetcher = if endpoints.is_literal_loopback_http() {
            fetcher.allow_private_loopback()
        } else {
            fetcher
        };
        Self {
            endpoints,
            limits,
            fetcher,
        }
    }

    #[doc = "Configure an explicit `SOCKS5h` proxy URL (for `.onion` endpoints)."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns [`FetchError::InvalidProxy`] if the proxy is not a valid `socks5h://` URL."]
    pub fn with_proxy(mut self, proxy: Option<&str>) -> Result<Self, FetchError> {
        self.fetcher = self
            .fetcher
            .with_socks5h_proxy(proxy)
            .map_err(map_http_error)?;
        Ok(self)
    }

    #[doc = "Permit loopback and private resolved IP addresses for an explicit local endpoint."]
    #[must_use]
    pub fn allow_private_loopback(mut self) -> Self {
        self.fetcher = self.fetcher.allow_private_loopback();
        self
    }

    #[doc = "Perform one planned request and parse its response into a [`FetchResult`]."]
    #[doc = ""]
    #[doc = "Cancellation is checked before the request and between body chunks."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns a redacted failure for transport, Tor proxy, status, size, deadline,"]
    #[doc = "cancellation, or parse problems. Nothing is returned for partial or rejected payloads."]
    pub fn fetch(
        &self,
        request: &Request,
        cancel: &CancellationToken,
    ) -> Result<FetchResult, FetchError> {
        if cancel.is_cancelled() {
            return Err(FetchError::Cancelled);
        }
        let deadline = self.fetcher.deadline(None).map_err(map_http_error)?;
        match request {
            Request::Archive(archive) => {
                let path = Endpoints::archive_path(archive.pair());
                let reply = self.get(
                    &path,
                    archive.if_none_match(),
                    self.limits.max_archive_bytes,
                    deadline,
                    cancel,
                )?;
                let etag = extract_etag(&reply);
                if reply.status == 304 {
                    return Ok(FetchResult::NotModified { etag });
                }
                let batch =
                    parse_archive(archive.pair(), &reply.body, self.limits.max_archive_bytes)?
                        .with_etag(etag);
                Ok(FetchResult::Batch(batch))
            }
            Request::Recent(recent) => {
                let path = Endpoints::recent_path(recent);
                let reply = self.get(
                    &path,
                    recent.if_none_match(),
                    self.limits.max_recent_bytes,
                    deadline,
                    cancel,
                )?;
                let etag = extract_etag(&reply);
                if reply.status == 304 {
                    return Ok(FetchResult::NotModified { etag });
                }
                let batch = parse_recent(recent, &reply.body, self.limits.max_recent_bytes)?
                    .with_etag(etag);
                Ok(FetchResult::Batch(batch))
            }
            Request::Current(current) => {
                let path = Endpoints::current_path(current.pair());
                let reply =
                    self.get(&path, None, self.limits.max_recent_bytes, deadline, cancel)?;
                let etag = extract_etag(&reply);
                if reply.status == 304 {
                    return Ok(FetchResult::NotModified { etag });
                }
                let batch = parse_current(current, &reply.body, self.limits.max_recent_bytes)?
                    .with_etag(etag);
                Ok(FetchResult::Batch(batch))
            }
        }
    }

    fn get(
        &self,
        path: &str,
        if_none_match: Option<&str>,
        max_bytes: usize,
        deadline: std::time::Instant,
        cancel: &CancellationToken,
    ) -> Result<Reply, FetchError> {
        let url = self
            .endpoints
            .api_root()
            .join(path)
            .map_err(map_http_error)?;
        let reply = self
            .fetcher
            .execute_with_limit_cancellable(
                deadline,
                max_bytes,
                &|| cancel.is_cancelled(),
                |http| {
                    let builder = http.get(url);
                    match if_none_match {
                        Some(etag) => builder.header("If-None-Match", etag),
                        None => builder,
                    }
                },
            )
            .map_err(map_http_error)?;
        if reply.status == 304 || (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(FetchError::Status(reply.status))
    }
}

fn extract_etag(reply: &Reply) -> Option<String> {
    let value = reply.headers.get("etag")?;
    let Ok(text) = value.to_str() else {
        return None;
    };
    let trimmed = text.trim();
    if trimmed.is_empty()
        || trimmed.len() > MAX_ETAG_BYTES
        || trimmed.bytes().any(|byte| byte.is_ascii_control())
    {
        return None;
    }
    Some(trimmed.to_owned())
}

fn map_http_error(error: clams_http::Error) -> FetchError {
    match error.kind() {
        Kind::InvalidLimits => FetchError::InvalidLimits,
        Kind::TorProxyRequired => FetchError::TorProxyRequired,
        Kind::DisallowedAddress => FetchError::DisallowedAddress,
        Kind::InvalidEndpoint => FetchError::Endpoint(EndpointError::Invalid),
        Kind::Cancelled => FetchError::Cancelled,
        Kind::Timeout => FetchError::Timeout,
        Kind::Busy => FetchError::Busy,
        Kind::DnsResolution => FetchError::DnsResolution,
        Kind::ResponseTooLarge => FetchError::TooLarge,
        Kind::ClientSetup | Kind::InvalidCertificateAuthority => {
            if matches!(error, clams_http::Error::InvalidProxy) {
                FetchError::InvalidProxy
            } else {
                FetchError::ClientSetup(error)
            }
        }
        Kind::RequestEncoding | Kind::InvalidCredential | Kind::Transport | _ => {
            FetchError::Transport(error)
        }
    }
}
