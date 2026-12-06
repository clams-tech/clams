#![doc = r" Request routing for the archive and recent rate endpoints."]
use chrono::DateTime;
use clams_rates::{CurrencyPair, MAX_RECENT_RATES, ModelError, UtcHour, render_rates};
use hyper::{
    HeaderMap, Method, StatusCode,
    header::{
        ETAG, HeaderValue, IF_MODIFIED_SINCE, IF_NONE_MATCH, LAST_MODIFIED, RETRY_AFTER, ToStrError,
    },
    http::request::Parts,
};

use crate::{
    pairs::PairError,
    reply::Reply,
    snapshot::{Archive, Snapshot},
};

const ARCHIVE_PREFIX: &str = "/v1/archive/";
const RECENT_PREFIX: &str = "/v1/recent/";
const CURRENT_PREFIX: &str = "/v1/current/";
const ARCHIVE_CACHE: &str = "public, max-age=3600";
const RECENT_CACHE: &str = "public, max-age=60";
const NOT_READY_RETRY_SECONDS: u64 = 30;

#[doc = "The ways a request can fail before a reply exists."]
#[derive(Debug, thiserror::Error)]
pub(crate) enum RouteError {
    #[doc = "No such resource."]
    #[error("not found")]
    NotFound,
    #[doc = "The pair text was not a valid pair."]
    #[error("not a pair")]
    UnknownPair(#[source] ModelError),
    #[doc = "Only GET and HEAD are served."]
    #[error("method not allowed")]
    MethodNotAllowed,
    #[doc = "The query was malformed."]
    #[error("{0}")]
    BadRequest(&'static str),
    #[doc = "`from` or `to` was not Unix seconds on an hour."]
    #[error("from and to must be Unix seconds on the hour")]
    BadHour(#[source] ModelError),
    #[doc = "A conditional request header was not visible ASCII."]
    #[error("conditional request header is not text")]
    BadConditionalHeader(#[source] ToStrError),
    #[doc = "`If-Modified-Since` was not an HTTP date."]
    #[error("if-modified-since is not a date")]
    BadModifiedSince(#[source] chrono::ParseError),
    #[doc = "The first data has not been loaded yet."]
    #[error("not ready")]
    NotReady,
    #[doc = "Deriving rates failed."]
    #[error("deriving rates failed")]
    Pair(#[source] PairError),
    #[doc = "Rendering rates failed."]
    #[error("rendering rates failed")]
    Render(#[source] std::fmt::Error),
    #[doc = "System clock could not determine the current UTC hour."]
    #[error(transparent)]
    Clock(#[from] crate::clock::ClockError),
}

impl RouteError {
    #[doc = "The client-visible reply. It never repeats request input."]
    pub(crate) fn reply(&self) -> Reply {
        match self {
            Self::NotFound | Self::UnknownPair(_) | Self::Pair(PairError::Unsupported) => {
                Reply::text(StatusCode::NOT_FOUND, "not found")
            }
            Self::MethodNotAllowed => Reply::method_not_allowed(),
            Self::BadRequest(message) => Reply::text(StatusCode::BAD_REQUEST, message),
            Self::BadConditionalHeader(_) | Self::BadModifiedSince(_) => Reply::text(
                StatusCode::BAD_REQUEST,
                "malformed conditional request header",
            ),
            Self::BadHour(_) => Reply::text(
                StatusCode::BAD_REQUEST,
                "from and to must be Unix seconds on the hour",
            ),
            Self::NotReady => Reply::text(StatusCode::SERVICE_UNAVAILABLE, "rates are loading")
                .with(RETRY_AFTER, HeaderValue::from(NOT_READY_RETRY_SECONDS)),
            Self::Pair(PairError::Arithmetic | PairError::Model(_))
            | Self::Render(_)
            | Self::Clock(_) => Reply::text(StatusCode::INTERNAL_SERVER_ERROR, "internal error"),
        }
    }
}

#[doc = "Token cost of a request: bulk archives cost more than anything else."]
pub(crate) fn cost(path: &str) -> u32 {
    if path.starts_with(ARCHIVE_PREFIX) {
        5
    } else {
        1
    }
}

#[doc = "Answer a request from the current snapshot, or `None` while the first one loads."]
pub(crate) fn route(snapshot: Option<&Snapshot>, parts: &Parts) -> Result<Reply, RouteError> {
    let is_head = match parts.method {
        Method::GET => false,
        Method::HEAD => true,
        _ => return Err(RouteError::MethodNotAllowed),
    };
    let snapshot = snapshot.ok_or(RouteError::NotReady)?;
    let path = parts.uri.path();
    let reply = if path == "/healthz" {
        Reply::text(StatusCode::OK, "ok")
    } else if let Some(name) = path.strip_prefix(ARCHIVE_PREFIX) {
        archive(snapshot, name, &parts.headers)?
    } else if let Some(name) = path.strip_prefix(RECENT_PREFIX) {
        recent(snapshot, name, parts.uri.query().unwrap_or_default())?
    } else if let Some(name) = path.strip_prefix(CURRENT_PREFIX) {
        current(snapshot, name)?
    } else {
        return Err(RouteError::NotFound);
    };
    if is_head {
        Ok(reply.without_body())
    } else {
        Ok(reply)
    }
}

fn archive(snapshot: &Snapshot, name: &str, headers: &HeaderMap) -> Result<Reply, RouteError> {
    let pair: CurrencyPair = name
        .strip_suffix(".csv")
        .ok_or(RouteError::NotFound)?
        .parse()
        .map_err(RouteError::UnknownPair)?;
    let archive = snapshot.archive(&pair).ok_or(RouteError::NotFound)?;
    if is_fresh(headers, archive)? {
        return Ok(Reply::not_modified(&archive.etag, &archive.last_modified));
    }
    Ok(Reply::csv(archive.body.clone(), ARCHIVE_CACHE)
        .with(ETAG, archive.etag.clone())
        .with(LAST_MODIFIED, archive.last_modified.clone()))
}

fn is_fresh(headers: &HeaderMap, archive: &Archive) -> Result<bool, RouteError> {
    if let Some(candidates) = headers.get(IF_NONE_MATCH) {
        let text = candidates
            .to_str()
            .map_err(RouteError::BadConditionalHeader)?;
        return Ok(text.split(',').map(str::trim).any(|candidate| {
            candidate == "*"
                || candidate.strip_prefix("W/").unwrap_or(candidate).as_bytes()
                    == archive.etag.as_bytes()
        }));
    }
    let Some(since) = headers.get(IF_MODIFIED_SINCE) else {
        return Ok(false);
    };
    let text = since.to_str().map_err(RouteError::BadConditionalHeader)?;
    let since = DateTime::parse_from_rfc2822(text).map_err(RouteError::BadModifiedSince)?;
    Ok(since.timestamp() >= archive.last_modified_secs)
}

fn recent(snapshot: &Snapshot, name: &str, query: &str) -> Result<Reply, RouteError> {
    let pair: CurrencyPair = name.parse().map_err(RouteError::UnknownPair)?;
    let quote = pair.quote().as_str();
    if quote != "USD" && crate::cross::fx_spec(quote).is_none() {
        return Err(RouteError::NotFound);
    }
    let (from, to) = window(query)?;
    check_window(snapshot.latest(), from, to)?;
    let rates = snapshot.recent(&pair, from, to).map_err(RouteError::Pair)?;
    let body = render_rates(&rates).map_err(RouteError::Render)?;
    Ok(Reply::csv(body.into_bytes(), RECENT_CACHE))
}

fn current(snapshot: &Snapshot, name: &str) -> Result<Reply, RouteError> {
    let pair: CurrencyPair = name.parse().map_err(RouteError::UnknownPair)?;
    let quote = pair.quote().as_str();
    if quote != "USD" && crate::cross::fx_spec(quote).is_none() {
        return Err(RouteError::NotFound);
    }
    let at = crate::clock::wall_hour()?;
    let rates = snapshot.current(&pair, at).map_err(RouteError::Pair)?;
    let body = render_rates(&rates).map_err(RouteError::Render)?;
    Ok(Reply::csv(body.into_bytes(), RECENT_CACHE))
}

fn window(query: &str) -> Result<(UtcHour, UtcHour), RouteError> {
    let (mut from, mut to) = (None, None);
    for field in query.split('&') {
        let (key, value) = field
            .split_once('=')
            .ok_or(RouteError::BadRequest("malformed query"))?;
        let slot = match key {
            "from" => &mut from,
            "to" => &mut to,
            _ => return Err(RouteError::BadRequest("unknown query parameter")),
        };
        let hour = UtcHour::parse_unix_seconds(value).map_err(RouteError::BadHour)?;
        if slot.replace(hour).is_some() {
            return Err(RouteError::BadRequest("duplicate query parameter"));
        }
    }
    from.zip(to)
        .ok_or(RouteError::BadRequest("from and to are required"))
}

fn check_window(latest: UtcHour, from: UtcHour, to: UtcHour) -> Result<(), RouteError> {
    if to < from {
        return Err(RouteError::BadRequest("to is before from"));
    }
    if to.inclusive_hours_from(from) > MAX_RECENT_RATES {
        return Err(RouteError::BadRequest("window exceeds 1000 hours"));
    }
    if from.hours() < latest.hours().saturating_sub(MAX_RECENT_RATES) {
        return Err(RouteError::BadRequest(
            "window is older than the recent range; download the archive",
        ));
    }
    Ok(())
}
