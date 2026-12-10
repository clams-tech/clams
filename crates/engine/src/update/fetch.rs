#![doc = "Validated release URLs, bounded HTTPS downloads with explicit redirect checking and latest-tag lookup."]

use std::fmt;
use std::time::{Duration, Instant};

use clams_http::{ApiRoot, Ceiling, Cleartext, Fetcher, Limits, Reply};
use clams_ledger::CancellationToken;

use super::UpdateError;
use super::target::ReleaseVersion;

#[doc = "Maximum number of HTTP redirects followed while fetching one release asset."]
const MAX_REDIRECTS: usize = 5;
#[doc = "Timeout for resolving the latest tag or downloading manifest metadata."]
pub(super) const METADATA_TIMEOUT: Duration = Duration::from_secs(30);
#[doc = "Timeout for downloading a platform release archive."]
pub(super) const ARCHIVE_TIMEOUT: Duration = Duration::from_secs(300);
#[doc = "Maximum response body read when following a redirect or probing `/latest`."]
const REDIRECT_PROBE_BYTES: usize = 64 * 1024;

#[doc = "Validated base URL of Clams GitHub Releases (or a loopback mirror for tests)."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseSource {
    base: String,
    allow_loopback_http: bool,
}

impl ReleaseSource {
    #[doc = "Parses a release base URL (`https://`, or `http://` only for a literal loopback IP)."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns [`UpdateError::InvalidReleaseUrl`] when the URL uses an unsupported scheme or carries credentials, query or fragment."]
    pub fn parse(raw: &str) -> Result<Self, UpdateError> {
        let trimmed = raw.trim().trim_end_matches('/');
        if trimmed.is_empty() {
            return Err(UpdateError::InvalidReleaseUrl);
        }
        let parsed = ApiRoot::parse(trimmed, Cleartext::LiteralLoopback)
            .or(Err(UpdateError::InvalidReleaseUrl))?;
        drop(parsed);
        let allow_loopback_http = trimmed.starts_with("http://");
        Ok(Self {
            base: trimmed.to_owned(),
            allow_loopback_http,
        })
    }

    #[doc = "The validated base URL without a trailing slash."]
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.base
    }

    #[doc = "Whether this source explicitly uses cleartext loopback HTTP (for local testing)."]
    pub(super) const fn allows_loopback_http(&self) -> bool {
        self.allow_loopback_http
    }

    #[doc = "The `/latest` redirect endpoint used to discover the newest release tag."]
    pub(super) fn latest_url(&self) -> String {
        format!("{}/latest", self.base)
    }

    #[doc = "The human-facing release page URL for `tag`."]
    #[must_use]
    pub fn tag_url(&self, tag: &str) -> String {
        format!("{}/tag/{tag}", self.base)
    }

    #[doc = "The asset download URL for `file` attached to `tag`."]
    pub(super) fn download_url(&self, tag: &str, file: &str) -> String {
        format!("{}/download/{tag}/{file}", self.base)
    }
}

impl fmt::Display for ReleaseSource {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.base)
    }
}

#[doc = "Resolves the latest release tag by inspecting the redirect `Location` of `<source>/latest`."]
pub(super) fn resolve_latest_version(
    source: &ReleaseSource,
    cancellation: &CancellationToken,
) -> Result<ReleaseVersion, UpdateError> {
    let url = source.latest_url();
    let deadline = deadline_after(METADATA_TIMEOUT, &url)?;
    let reply = fetch_once(
        &url,
        source.allows_loopback_http(),
        REDIRECT_PROBE_BYTES,
        METADATA_TIMEOUT,
        deadline,
        cancellation,
    )?;
    if !is_redirect(reply.status) {
        return Err(UpdateError::DownloadStatus {
            url,
            status: reply.status,
        });
    }
    let location = header_location(&reply, &url)?;
    let tag = extract_tag_from_location(location).ok_or_else(|| UpdateError::Redirect {
        url,
        reason: format!("latest redirect `{location}` did not end in `/tag/<version>`"),
    })?;
    ReleaseVersion::from_tag(tag)
}

#[doc = "Downloads `url` into memory, following up to five validated redirects within `timeout` and `max_bytes`."]
pub(super) fn get_bytes(
    url: &str,
    allow_loopback_http: bool,
    max_bytes: usize,
    timeout: Duration,
    cancellation: &CancellationToken,
) -> Result<Vec<u8>, UpdateError> {
    let deadline = deadline_after(timeout, url)?;
    let mut current = url.to_owned();
    let mut allow_http = allow_loopback_http;
    for _ in 0..=MAX_REDIRECTS {
        let reply = fetch_once(
            &current,
            allow_http,
            max_bytes,
            timeout,
            deadline,
            cancellation,
        )?;
        if is_redirect(reply.status) {
            let location = header_location(&reply, &current)?;
            let next = resolve_redirect(&current, location, allow_http)?;
            allow_http = allow_http && next.starts_with("http://");
            current = next;
            continue;
        }
        if reply.status != 200 {
            return Err(UpdateError::DownloadStatus {
                url: current,
                status: reply.status,
            });
        }
        return Ok(reply.body);
    }
    Err(UpdateError::Redirect {
        url: url.to_owned(),
        reason: format!("exceeded maximum of {MAX_REDIRECTS} redirects"),
    })
}

fn fetch_once(
    url: &str,
    allow_loopback_http: bool,
    max_bytes: usize,
    timeout: Duration,
    deadline: Instant,
    cancellation: &CancellationToken,
) -> Result<Reply, UpdateError> {
    if cancellation.is_cancelled() {
        return Err(UpdateError::Cancelled);
    }
    let origin = origin_of(url).ok_or_else(|| UpdateError::Redirect {
        url: url.to_owned(),
        reason: "URL has no valid scheme and host".to_owned(),
    })?;
    let cleartext = if allow_loopback_http {
        Cleartext::LiteralLoopback
    } else {
        Cleartext::Never
    };
    let root = ApiRoot::parse(&origin, cleartext).map_err(|source| UpdateError::Download {
        url: url.to_owned(),
        source,
    })?;
    let limits = Limits::new(
        timeout,
        max_bytes,
        Ceiling {
            max_timeout: None,
            max_response_bytes: max_bytes,
        },
    )
    .map_err(|source| UpdateError::Download {
        url: url.to_owned(),
        source,
    })?;
    let fetcher: Fetcher = crate::plugins::fetcher(&origin, root, limits);
    let is_cancelled = || cancellation.is_cancelled();
    fetcher
        .execute_with_limit_cancellable(deadline, max_bytes, &is_cancelled, |client| {
            client.get(url)
        })
        .map_err(|source| map_http_error(url, source))
}

fn map_http_error(url: &str, source: clams_http::Error) -> UpdateError {
    if matches!(source, clams_http::Error::Cancelled) {
        UpdateError::Cancelled
    } else {
        UpdateError::Download {
            url: url.to_owned(),
            source,
        }
    }
}

fn deadline_after(timeout: Duration, url: &str) -> Result<Instant, UpdateError> {
    Instant::now()
        .checked_add(timeout)
        .ok_or_else(|| UpdateError::Download {
            url: url.to_owned(),
            source: clams_http::Error::Timeout,
        })
}

const fn is_redirect(status: u16) -> bool {
    matches!(status, 301 | 302 | 303 | 307 | 308)
}

fn header_location<'a>(reply: &'a Reply, url: &str) -> Result<&'a str, UpdateError> {
    let value = reply
        .headers
        .get("location")
        .ok_or_else(|| UpdateError::Redirect {
            url: url.to_owned(),
            reason: "redirect response had no Location header".to_owned(),
        })?;
    let text = value.to_str().map_err(|source| UpdateError::Redirect {
        url: url.to_owned(),
        reason: format!("Location header is not valid ASCII: {source}"),
    })?;
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(UpdateError::Redirect {
            url: url.to_owned(),
            reason: "Location header was empty".to_owned(),
        });
    }
    Ok(trimmed)
}

pub(super) fn resolve_redirect(
    current_url: &str,
    location: &str,
    allow_loopback_http: bool,
) -> Result<String, UpdateError> {
    let base_without_query = current_url.split(['?', '#']).next().unwrap_or(current_url);
    let base_dir = base_without_query
        .rsplit_once('/')
        .map_or(base_without_query, |(prefix, _)| prefix);
    let cleartext = if allow_loopback_http {
        Cleartext::LiteralLoopback
    } else {
        Cleartext::Never
    };
    let root = ApiRoot::parse(base_dir, cleartext).map_err(|source| UpdateError::Redirect {
        url: current_url.to_owned(),
        reason: format!("base URL is not valid for redirect: {source}"),
    })?;
    let resolved = root
        .join(location)
        .map_err(|source| UpdateError::Redirect {
            url: current_url.to_owned(),
            reason: format!("could not resolve redirect target `{location}`: {source}"),
        })?;
    let next = resolved.as_str().to_owned();
    let origin = origin_of(&next).ok_or_else(|| UpdateError::Redirect {
        url: current_url.to_owned(),
        reason: format!("redirect target `{next}` has no valid origin"),
    })?;
    if !allow_loopback_http && !next.starts_with("https://") {
        return Err(UpdateError::Redirect {
            url: current_url.to_owned(),
            reason: format!("redirect downgraded HTTPS request to `{next}`"),
        });
    }
    ApiRoot::parse(&origin, cleartext).map_err(|source| UpdateError::Redirect {
        url: current_url.to_owned(),
        reason: format!("redirect target `{next}` rejected: {source}"),
    })?;
    Ok(next)
}

fn origin_of(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    Some(format!("{scheme}://{authority}/"))
}

pub(super) fn extract_tag_from_location(location: &str) -> Option<&str> {
    let path = location.split(['?', '#']).next()?.trim_end_matches('/');
    let (prefix, tag) = path.rsplit_once('/')?;
    if !prefix.ends_with("/tag") || tag.is_empty() {
        return None;
    }
    Some(tag)
}
