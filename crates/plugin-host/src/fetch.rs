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

#[doc = r" Sends `request` when its URL is on an approved origin, before `call_deadline`."]
pub(crate) fn fetch(
    fetchers: &Fetchers,
    call_deadline: Instant,
    cancellation: &CancellationToken,
    request: Request,
) -> Result<Result<Response, String>, Refused> {
    let url = match Url::parse(&request.url) {
        Ok(url) => url,
        Err(error) => return Ok(Err(format!("invalid request URL: {error}"))),
    };
    let Some(target) = fetchers.admitting(&url) else {
        return Err(Refused(refused_origin(&url)));
    };
    if let Err(message) = validate_body_size(&request.body) {
        return Ok(Err(message));
    }
    Ok(send(
        &target.fetcher,
        call_deadline,
        cancellation,
        url,
        request,
    ))
}

#[doc = r" Validates every URL and body size in `requests` up front, then sends up to [`MAX_BATCH_REQUESTS`] requests concurrently."]
pub(crate) fn fetch_batch(
    fetchers: &Fetchers,
    call_deadline: Instant,
    cancellation: &CancellationToken,
    requests: Vec<Request>,
) -> Result<Vec<Result<Response, String>>, Refused> {
    let mut prepared = Vec::with_capacity(requests.len());
    for request in requests {
        match Url::parse(&request.url) {
            Err(error) => prepared.push(Err(format!("invalid request URL: {error}"))),
            Ok(url) => {
                let Some(target) = fetchers.admitting(&url) else {
                    return Err(Refused(refused_origin(&url)));
                };
                if let Err(message) = validate_body_size(&request.body) {
                    prepared.push(Err(message));
                } else {
                    prepared.push(Ok((&target.fetcher, url, request)));
                }
            }
        }
    }
    Ok(std::thread::scope(|scope| {
        let mut handles = Vec::with_capacity(prepared.len());
        for entry in prepared {
            handles.push(scope.spawn(move || match entry {
                Ok((fetcher, url, request)) => {
                    send(fetcher, call_deadline, cancellation, url, request)
                }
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
    }))
}

fn refused_origin(url: &Url) -> String {
    if url.scheme() == "https" {
        url.origin().ascii_serialization()
    } else {
        format!("a {} URL", url.scheme())
    }
}

fn send(
    fetcher: &Fetcher,
    call_deadline: Instant,
    cancellation: &CancellationToken,
    url: Url,
    request: Request,
) -> Result<Response, String> {
    let method = Method::from_bytes(request.method.as_bytes())
        .map_err(|error| format!("invalid request method: {error}"))?;
    let headers = request_headers(&request.headers)?;
    let deadline = fetcher
        .deadline(Some(call_deadline))
        .map_err(|error| error.to_string())?;
    let is_cancelled = || cancellation.is_cancelled();
    let reply = fetcher
        .execute_cancellable(deadline, &is_cancelled, |client| {
            client
                .request(method, url)
                .headers(headers)
                .body(request.body)
        })
        .map_err(|error| error.to_string())?;
    response(reply)
}

fn request_headers(pairs: &[(String, String)]) -> Result<HeaderMap, String> {
    let mut headers = HeaderMap::with_capacity(pairs.len());
    for (name, value) in pairs {
        let name = HeaderName::from_bytes(name.as_bytes())
            .map_err(|error| format!("invalid request header name: {error}"))?;
        let value = HeaderValue::from_str(value)
            .map_err(|error| format!("invalid value for request header {name}: {error}"))?;
        headers.append(name, value);
    }
    Ok(headers)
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
