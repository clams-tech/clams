#![doc = r" The `clams:connector/http` import: sends a plugin's request only to an approved HTTPS origin, through `clams-http` bounds."]

use std::time::Instant;

use clams_http::{Fetcher, Reply, Tls};
use reqwest::Method;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use url::Url;

use crate::limits::HostLimits;
use crate::manifest::Origin;
use crate::wit::{Request, Response};

#[doc = r" One approved origin and its lazily built, bounded client."]
pub(crate) struct OriginFetcher {
    origin: Origin,
    fetcher: Fetcher,
}

#[doc = r" A request the sandbox refuses outright: the URL is not on an approved origin."]
pub(crate) struct Refused(pub(crate) String);

#[doc = r" Builds one bounded client per approved origin; none connects until the plugin fetches."]
pub(crate) fn origin_fetchers(
    origins: &[Origin],
    limits: &HostLimits,
    tls: &Tls,
) -> Result<Vec<OriginFetcher>, clams_http::Error> {
    origins
        .iter()
        .map(|origin| {
            let root =
                clams_http::ApiRoot::parse(&origin.to_string(), clams_http::Cleartext::Never)?;
            Ok(OriginFetcher {
                origin: origin.clone(),
                fetcher: Fetcher::new(root, limits.http(), tls.clone()),
            })
        })
        .collect()
}

#[doc = r" Sends `request` when its URL is on an approved origin, before `call_deadline`."]
#[doc = r""]
#[doc = r" A URL off the approved origins is [`Refused`] and stops the call. Redirects are never"]
#[doc = r" followed: a 3xx reaches the plugin as a response, and fetching its target is checked"]
#[doc = r" like any other URL. Other failures go back to the plugin as text."]
pub(crate) fn fetch(
    fetchers: &[OriginFetcher],
    call_deadline: Instant,
    request: Request,
) -> Result<Result<Response, String>, Refused> {
    let url = match Url::parse(&request.url) {
        Ok(url) => url,
        Err(error) => return Ok(Err(format!("invalid request URL: {error}"))),
    };
    let Some(target) = fetchers.iter().find(|target| target.origin.admits(&url)) else {
        return Err(Refused(refused_origin(&url)));
    };
    Ok(send(&target.fetcher, call_deadline, url, request))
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
    url: Url,
    request: Request,
) -> Result<Response, String> {
    let method = Method::from_bytes(request.method.as_bytes())
        .map_err(|error| format!("invalid request method: {error}"))?;
    let headers = request_headers(&request.headers)?;
    let deadline = fetcher
        .deadline(Some(call_deadline))
        .map_err(|error| error.to_string())?;
    let reply = fetcher
        .execute(deadline, |client| {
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
