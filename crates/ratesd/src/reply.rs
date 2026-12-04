#![doc = r" HTTP reply type with its fixed security headers."]
use bytes::Bytes;
use http_body_util::Full;
use hyper::{
    Response, StatusCode,
    header::{
        ACCESS_CONTROL_ALLOW_ORIGIN, ALLOW, CACHE_CONTROL, CONTENT_LENGTH, CONTENT_TYPE, ETAG,
        HeaderName, HeaderValue, LAST_MODIFIED, RETRY_AFTER,
    },
};

const NOSNIFF: HeaderName = HeaderName::from_static("x-content-type-options");
const TEXT: &str = "text/plain; charset=utf-8";
const CSV: &str = "text/csv; charset=utf-8";

#[doc = "A response decided by routing, independent of the HTTP server types."]
#[derive(Clone, Debug)]
pub(crate) struct Reply {
    pub status: StatusCode,
    pub headers: Vec<(HeaderName, HeaderValue)>,
    pub body: Bytes,
}

impl Reply {
    #[doc = "A short plain-text reply that never echoes request input."]
    pub(crate) fn text(status: StatusCode, message: &'static str) -> Self {
        Self {
            status,
            headers: vec![(CONTENT_TYPE, HeaderValue::from_static(TEXT))],
            body: Bytes::from_static(message.as_bytes()),
        }
    }

    #[doc = "A CSV body with a cache lifetime."]
    pub(crate) fn csv(body: impl Into<Bytes>, cache_control: &'static str) -> Self {
        Self {
            status: StatusCode::OK,
            headers: vec![
                (CONTENT_TYPE, HeaderValue::from_static(CSV)),
                (CACHE_CONTROL, HeaderValue::from_static(cache_control)),
            ],
            body: body.into(),
        }
    }

    #[doc = "Add a header."]
    #[must_use]
    pub(crate) fn with(mut self, name: HeaderName, value: HeaderValue) -> Self {
        self.headers.push((name, value));
        self
    }

    #[doc = "A 304 reply that repeats the validators."]
    pub(crate) fn not_modified(etag: &HeaderValue, last_modified: &HeaderValue) -> Self {
        Self {
            status: StatusCode::NOT_MODIFIED,
            headers: vec![(ETAG, etag.clone()), (LAST_MODIFIED, last_modified.clone())],
            body: Bytes::new(),
        }
    }

    #[doc = "A 429 reply telling the client when to retry."]
    pub(crate) fn limited(retry_after_secs: u64) -> Self {
        Self::text(StatusCode::TOO_MANY_REQUESTS, "rate limit exceeded")
            .with(RETRY_AFTER, HeaderValue::from(retry_after_secs))
    }

    #[doc = "A 405 reply naming the allowed methods."]
    pub(crate) fn method_not_allowed() -> Self {
        Self::text(StatusCode::METHOD_NOT_ALLOWED, "method not allowed")
            .with(ALLOW, HeaderValue::from_static("GET, HEAD"))
    }

    #[doc = "Strip the message body for `HEAD` responses while keeping the matching `Content-Length`."]
    #[must_use]
    pub(crate) fn without_body(mut self) -> Self {
        if self.status != StatusCode::NOT_MODIFIED {
            let len = self.body.len();
            if !self
                .headers
                .iter()
                .any(|(name, _value)| *name == CONTENT_LENGTH)
            {
                self.headers.push((CONTENT_LENGTH, HeaderValue::from(len)));
            }
        }
        self.body = Bytes::new();
        self
    }

    #[doc = "Convert to a hyper response, adding headers every response carries."]
    pub(crate) fn into_response(self) -> Response<Full<Bytes>> {
        let mut response = Response::new(Full::new(self.body));
        *response.status_mut() = self.status;
        let headers = response.headers_mut();
        headers.insert(NOSNIFF, HeaderValue::from_static("nosniff"));
        headers.insert(ACCESS_CONTROL_ALLOW_ORIGIN, HeaderValue::from_static("*"));
        for (name, value) in self.headers {
            headers.insert(name, value);
        }
        response
    }
}
