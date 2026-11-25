#![doc = r" Blocking HTTP fetcher that bounds time and response size per request."]
use std::{fmt, io::Read, sync::Mutex, time::Instant};

use reqwest::{blocking, redirect};

use crate::{ApiRoot, Error, Limits, Tls, bounded_deadline, ensure_unexpired, remaining};

#[doc = r" Exact bounded HTTP response evidence."]
#[derive(Clone, PartialEq, Eq)]
pub struct Reply {
    #[doc = r" HTTP status, including non-success statuses."]
    pub status: u16,
    #[doc = r" Response headers as received."]
    pub headers: reqwest::header::HeaderMap,
    #[doc = r" Exact bounded response body."]
    pub body: Vec<u8>,
}

#[doc = r" Exact HTTP response evidence tied to the closed request that produced it."]
#[doc = r""]
#[doc = r" Debug output omits the request and the body."]
#[derive(Clone, PartialEq, Eq)]
pub struct Response<R> {
    #[doc = r" Closed request that produced this response."]
    pub request: R,
    #[doc = r" HTTP status, including non-success statuses."]
    pub status: u16,
    #[doc = r" Exact bounded response body, including malformed protocol payloads."]
    pub body: Vec<u8>,
}

impl<R> Response<R> {
    #[doc = r" Attach the closed request to a bounded reply."]
    #[must_use]
    pub fn new(request: R, reply: Reply) -> Self {
        Self {
            request,
            status: reply.status,
            body: reply.body,
        }
    }
}

impl<R> fmt::Debug for Response<R> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Response")
            .field("status", &self.status)
            .field("body_bytes", &self.body.len())
            .finish_non_exhaustive()
    }
}

#[doc = r" Whether a fetcher hands back response bodies as received or decoded from gzip or deflate."]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum BodyEncoding {
    #[doc = r" Bodies are returned byte for byte as received; nothing is decompressed."]
    #[default]
    Exact,
    #[doc = r" The client advertises `Accept-Encoding: gzip, deflate` and returns the decoded body,"]
    #[doc = r" bounded by the response-size limit after decoding, without `Content-Encoding` or"]
    #[doc = r" `Content-Length` headers."]
    Decoded,
}

#[doc = r" One endpoint's lazily built, bounded blocking HTTP client."]
pub struct Fetcher {
    http: Mutex<Option<blocking::Client>>,
    root: ApiRoot,
    limits: Limits,
    tls: Tls,
    proxy: Option<Box<reqwest::Proxy>>,
    encoding: BodyEncoding,
}

impl fmt::Debug for Fetcher {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Client")
            .field("limits", &self.limits)
            .finish_non_exhaustive()
    }
}

impl Fetcher {
    #[doc = r" Assemble state only. DNS and client construction wait for the first request."]
    #[must_use]
    pub const fn new(root: ApiRoot, limits: Limits, tls: Tls) -> Self {
        Self {
            http: Mutex::new(None),
            root,
            limits,
            tls,
            proxy: None,
            encoding: BodyEncoding::Exact,
        }
    }

    #[doc = r" Uses `encoding` for every response this fetcher returns."]
    #[must_use]
    pub fn with_body_encoding(mut self, encoding: BodyEncoding) -> Self {
        self.encoding = encoding;
        self.http = Mutex::new(None);
        self
    }

    #[doc = "Uses an explicit proxy for onion targets, resolving their names remotely."]
    #[doc = "# Errors"]
    #[doc = "Returns a client-setup error if reqwest rejects the validated proxy; no network request is made."]
    pub fn with_proxy(mut self, proxy: Option<url::Url>) -> Result<Self, Error> {
        self.proxy = proxy
            .map(|proxy| reqwest::Proxy::all(proxy).map(Box::new))
            .transpose()
            .map_err(Error::ClientBuild)?;
        self.http = Mutex::new(None);
        Ok(self)
    }

    #[doc = r" The validated API root requests are joined onto."]
    #[must_use]
    pub const fn root(&self) -> &ApiRoot {
        &self.root
    }

    #[doc = r" The request bounds this fetcher enforces."]
    #[must_use]
    pub const fn limits(&self) -> &Limits {
        &self.limits
    }

    #[doc = r" The earlier of the configured timeout and the caller's deadline."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`Error::Timeout`] when the configured deadline overflows."]
    pub fn deadline(&self, requested: Option<Instant>) -> Result<Instant, Error> {
        bounded_deadline(self.limits.timeout(), requested)
    }

    #[doc = r" Send one request and retain its exact bounded response."]
    #[doc = r""]
    #[doc = r" `request` attaches the method, URL, headers, and body to the cached client."]
    #[doc = r" Non-2xx statuses are returned; over-limit or interrupted bodies never are."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns setup, DNS, transfer, timeout, or response-size failures."]
    pub fn execute(
        &self,
        deadline: Instant,
        request: impl FnOnce(&blocking::Client) -> blocking::RequestBuilder,
    ) -> Result<Reply, Error> {
        self.execute_with_limit(deadline, self.limits.max_response_bytes(), request)
    }

    #[doc = r" Like [`Self::execute`], retaining at most `max_bytes` of the body instead of the"]
    #[doc = r" configured bound, for requests whose responses are legitimately larger."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the same failures as [`Self::execute`]."]
    pub fn execute_with_limit(
        &self,
        deadline: Instant,
        max_bytes: usize,
        request: impl FnOnce(&blocking::Client) -> blocking::RequestBuilder,
    ) -> Result<Reply, Error> {
        let http = self.http_client(deadline)?;
        let response = request(&http)
            .timeout(remaining(deadline)?)
            .send()
            .map_err(|source| Error::from_send(source, deadline))?;
        ensure_unexpired(deadline)?;
        Self::retain(response, deadline, max_bytes)
    }

    fn retain(
        response: blocking::Response,
        deadline: Instant,
        max_bytes: usize,
    ) -> Result<Reply, Error> {
        let status = response.status().as_u16();
        let headers = response.headers().clone();
        let bound = u64::try_from(max_bytes).map_err(Error::BoundConversion)?;
        if response
            .content_length()
            .is_some_and(|length| length > bound)
        {
            return Err(Error::ResponseTooLarge);
        }
        let mut body = Vec::new();
        response
            .take(bound.saturating_add(1))
            .read_to_end(&mut body)
            .map_err(|source| Error::from_body(source, deadline))?;
        ensure_unexpired(deadline)?;
        if body.len() > max_bytes {
            return Err(Error::ResponseTooLarge);
        }
        Ok(Reply {
            status,
            headers,
            body,
        })
    }

    #[doc = r" The cached client, built on first use; a call that finds another building it waits for it."]
    fn http_client(&self, deadline: Instant) -> Result<blocking::Client, Error> {
        let mut cache = self.http.lock().or(Err(Error::CachePoisoned))?;
        if let Some(http) = cache.as_ref() {
            ensure_unexpired(deadline)?;
            return Ok(http.clone());
        }
        let http = self.build_http_client(deadline)?;
        *cache = Some(http.clone());
        Ok(http)
    }

    fn build_http_client(&self, deadline: Instant) -> Result<blocking::Client, Error> {
        let target = self.root.target()?;
        ensure_unexpired(deadline)?;
        let builder = blocking::Client::builder()
            .redirect(redirect::Policy::none())
            .no_proxy()
            .gzip(self.encoding == BodyEncoding::Decoded)
            .deflate(self.encoding == BodyEncoding::Decoded)
            .no_brotli()
            .no_zstd()
            .timeout(self.limits.timeout())
            .retry(reqwest::retry::never());
        let builder = if let Some(proxy) = self.proxy.as_ref().filter(|_| {
            target
                .host
                .rsplit_once('.')
                .is_some_and(|(_, suffix)| suffix.eq_ignore_ascii_case("onion"))
        }) {
            builder.proxy((**proxy).clone())
        } else {
            let addresses = clams_dns::resolve_all(target.dns_host, target.port, deadline)
                .map_err(Error::Dns)?;
            ensure_unexpired(deadline)?;
            builder.resolve_to_addrs(target.host, &addresses)
        };
        let builder = match &self.tls {
            Tls::WebPki => builder,
            Tls::AdditionalRoots(certificates) => certificates
                .iter()
                .cloned()
                .fold(builder, blocking::ClientBuilder::add_root_certificate),
            Tls::Preconfigured(config) => builder.use_preconfigured_tls((**config).clone()),
        };
        let http = builder.build().map_err(|source| {
            if Instant::now() >= deadline {
                Error::Timeout
            } else {
                Error::ClientBuild(source)
            }
        })?;
        ensure_unexpired(deadline)?;
        Ok(http)
    }
}

