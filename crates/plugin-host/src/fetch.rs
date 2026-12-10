#![doc = r" The `clams:connector/http` import: sends a plugin's single or batched requests only to approved origins and a configured user endpoint, through `clams-http` bounds."]

use std::sync::Arc;
use std::time::Instant;

use clams_http::{ApiRoot, BodyEncoding, Cleartext, Fetcher, Reply, Tls};
use clams_ledger::CancellationToken;
use reqwest::Method;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use url::Url;

use crate::connection::UserEndpoint;
use crate::limits::{HostLimits, MAX_REQUEST_BODY_BYTES};
use crate::manifest::Origin;
use crate::wit::{Request, Response};

#[doc = r" Maximum requests allowed in a single `fetch-batch` call."]
pub const MAX_BATCH_REQUESTS: usize = 8;

#[doc = r" One approved origin and its lazily built, bounded client."]
pub(crate) struct OriginFetcher {
    origin: url::Origin,
    require_https: bool,
    fetcher: Fetcher,
}

impl OriginFetcher {
    fn admits(&self, url: &Url) -> bool {
        (!self.require_https || url.scheme() == "https") && url.origin() == self.origin
    }
}

#[doc = r" A request the sandbox refuses outright: the URL is not on an approved origin."]
pub(crate) struct Refused(pub(crate) String);

#[doc = r" Where one call may send requests: the manifest's approved origins and, for a connector whose"]
#[doc = r" manifest sets `user_endpoint = true`, the endpoint its connection configures."]
#[derive(Clone)]
pub(crate) struct Fetchers {
    origins: Arc<[OriginFetcher]>,
    endpoint: Option<Arc<OriginFetcher>>,
}

impl Fetchers {
    #[doc = r" No origin at all, for a plugin that imports nothing."]
    pub(crate) fn none() -> Self {
        Self {
            origins: Vec::new().into(),
            endpoint: None,
        }
    }

    #[doc = r" These origins with `endpoint` admitted in place of any earlier one."]
    pub(crate) fn with_endpoint(&self, endpoint: Option<OriginFetcher>) -> Self {
        Self {
            origins: Arc::clone(&self.origins),
            endpoint: endpoint.map(Arc::new),
        }
    }

    fn admitting(&self, url: &Url) -> Option<&OriginFetcher> {
        self.origins
            .iter()
            .chain(self.endpoint.as_deref())
            .find(|target| target.admits(url))
    }
}

#[doc = r" Builds one bounded client per approved manifest origin."]
pub(crate) fn origin_fetchers(
    origins: &[Origin],
    limits: &HostLimits,
    tls: &Tls,
) -> Result<Fetchers, String> {
    let origins = origins
        .iter()
        .map(|origin| {
            let text = origin.to_string();
            let parsed = Url::parse(&text)
                .map_err(|error| format!("approved origin {text} is invalid: {error}"))?;
            let root =
                ApiRoot::parse(&text, Cleartext::Never).map_err(|error| error.to_string())?;
            Ok(OriginFetcher {
                origin: parsed.origin(),
                require_https: true,
                fetcher: Fetcher::new(root, limits.http(), tls.clone())
                    .with_body_encoding(BodyEncoding::Decoded),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(Fetchers {
        origins: origins.into(),
        endpoint: None,
    })
}

#[doc = r" Builds the bounded client of a connection's user-configured `endpoint`."]
pub(crate) fn endpoint_fetcher(
    endpoint: &UserEndpoint,
    limits: &HostLimits,
) -> Result<OriginFetcher, String> {
    let root = ApiRoot::parse(endpoint.as_str(), Cleartext::LiteralLoopback)
        .map_err(|error| error.to_string())?;
    let url = endpoint.url();
    Ok(OriginFetcher {
        origin: url.origin(),
        require_https: url.scheme() == "https",
        fetcher: Fetcher::new(root, limits.http(), endpoint.tls().clone())
            .with_body_encoding(BodyEncoding::Decoded)
            .allow_private_loopback(),
    })
}

fn validate_body_size(body: &[u8]) -> Result<(), String> {
    if body.len() > MAX_REQUEST_BODY_BYTES {
        return Err(format!(
            "request body exceeds {MAX_REQUEST_BODY_BYTES} bytes"
        ));
    }
    Ok(())
}

#[doc = r" A validated outbound plugin HTTP request ready to dispatch."]
pub(crate) struct PreparedRequest<'a> {
    fetcher: &'a Fetcher,
    url: Url,
    method: Method,
    headers: HeaderMap,
    body: Vec<u8>,
}

#[doc = r" Validates `request` against `fetchers`, records any sensitive URL or header values into"]
#[doc = r" `outbound_secrets`, and prepares it for dispatch without performing network I/O."]
pub(crate) fn prepare_request<'a>(
    fetchers: &'a Fetchers,
    request: Request,
    outbound_secrets: &mut Vec<Vec<u8>>,
) -> Result<Result<PreparedRequest<'a>, String>, Refused> {
    let url = match Url::parse(&request.url) {
        Ok(url) => url,
        Err(error) => return Ok(Err(format!("invalid request URL: {error}"))),
    };
    outbound_secrets.extend(clams_http::extract_url_secrets(&url));
    let Some(target) = fetchers.admitting(&url) else {
        return Err(Refused(refused_origin(&url)));
    };
    let headers = match request_headers(&request.headers, outbound_secrets) {
        Ok(headers) => headers,
        Err(message) => return Ok(Err(message)),
    };
    if let Err(message) = validate_body_size(&request.body) {
        return Ok(Err(message));
    }
    let method = match Method::from_bytes(request.method.as_bytes()) {
        Ok(method) => method,
        Err(error) => return Ok(Err(format!("invalid request method: {error}"))),
    };
    Ok(Ok(PreparedRequest {
        fetcher: &target.fetcher,
        url,
        method,
        headers,
        body: request.body,
    }))
}

#[doc = r" Dispatches up to [`MAX_BATCH_REQUESTS`] already-validated requests concurrently."]
pub(crate) fn send_batch(
    prepared: Vec<Result<PreparedRequest<'_>, String>>,
    call_deadline: Instant,
    cancellation: &CancellationToken,
) -> Vec<Result<Response, String>> {
    std::thread::scope(|scope| {
        let mut handles = Vec::with_capacity(prepared.len());
        for entry in prepared {
            handles.push(scope.spawn(move || match entry {
                Ok(request) => send(request, call_deadline, cancellation),
                Err(message) => Err(message),
            }));
        }
        handles
            .into_iter()
            .map(|handle| match handle.join() {
                Ok(result) => result,
                Err(payload) => {
                    let detail = payload
                        .downcast_ref::<&str>()
                        .copied()
                        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
                        .unwrap_or("unknown panic");
                    Err(format!("batch HTTP worker thread panicked: {detail}"))
                }
            })
            .collect()
    })
}

fn refused_origin(url: &Url) -> String {
    if url.scheme() == "https" {
        url.origin().ascii_serialization()
    } else {
        format!("a {} URL", url.scheme())
    }
}

#[doc = r" Dispatches one validated request before `call_deadline`, observing `cancellation`."]
pub(crate) fn send(
    prepared: PreparedRequest<'_>,
    call_deadline: Instant,
    cancellation: &CancellationToken,
) -> Result<Response, String> {
    let deadline = prepared
        .fetcher
        .deadline(Some(call_deadline))
        .map_err(|error| error.to_string())?;
    let is_cancelled = || cancellation.is_cancelled();
    let reply = prepared
        .fetcher
        .execute_cancellable(deadline, &is_cancelled, |client| {
            client
                .request(prepared.method, prepared.url)
                .headers(prepared.headers)
                .body(prepared.body)
        })
        .map_err(|error| error.to_string())?;
    response(reply)
}

fn fill_request_headers(pairs: &[(String, String)], headers: &mut HeaderMap) -> Result<(), String> {
    for (name, value) in pairs {
        let name = HeaderName::from_bytes(name.as_bytes())
            .map_err(|error| format!("invalid request header name: {error}"))?;
        let mut value = HeaderValue::from_str(value)
            .map_err(|error| format!("invalid value for request header {name}: {error}"))?;
        if clams_http::is_sensitive_header_name(&name) {
            value.set_sensitive(true);
        }
        headers.append(name, value);
    }
    Ok(())
}

fn request_headers(
    pairs: &[(String, String)],
    outbound_secrets: &mut Vec<Vec<u8>>,
) -> Result<HeaderMap, String> {
    let mut headers = HeaderMap::with_capacity(pairs.len());
    let result = fill_request_headers(pairs, &mut headers);
    outbound_secrets.extend(clams_http::extract_header_secrets(&headers));
    result.map(|()| headers)
}

fn response(reply: Reply) -> Result<Response, String> {
    let mut headers = Vec::with_capacity(reply.headers.len());
    for (name, value) in &reply.headers {
        let value = value
            .to_str()
            .map_err(|error| format!("response header {name} is not text: {error}"))?;
        headers.push((name.as_str().to_owned(), value.to_owned()));
    }
    Ok(Response {
        status: reply.status,
        headers,
        body: reply.body,
    })
}

