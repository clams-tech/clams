#![doc = r" Blocking HTTP fetcher that bounds time and response size per request."]
use std::{
    fmt,
    sync::{Arc, Mutex},
    time::Instant,
};

use reqwest::{blocking, dns, redirect};

use crate::{
    ApiRoot, Error, IpPolicy, Limits, Tls, bounded_deadline, ensure_unexpired,
    ip_policy::validate_resolved_addresses,
    proxy::{build_socks5h_proxy, parse_socks5h_proxy},
    remaining,
    root::is_onion,
};

mod response;

pub use response::{BodyEncoding, CancelCheck, Reply, Response};
use response::{ensure_not_cancelled, retain_cancellable};

#[doc = r" One endpoint's lazily built, bounded blocking HTTP client."]
pub struct Fetcher {
    http: Mutex<Option<blocking::Client>>,
    root: ApiRoot,
    limits: Limits,
    tls: Tls,
    proxy: Option<Box<reqwest::Proxy>>,
    encoding: BodyEncoding,
    ip_policy: IpPolicy,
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
            ip_policy: IpPolicy::PublicOnly,
        }
    }

    #[doc = r" Uses `encoding` for every response this fetcher returns."]
    #[must_use]
    pub fn with_body_encoding(mut self, encoding: BodyEncoding) -> Self {
        self.encoding = encoding;
        self.http = Mutex::new(None);
        self
    }

    #[doc = r" Configures the post-DNS IP address policy enforced before connecting."]
    #[must_use]
    pub fn with_ip_policy(mut self, ip_policy: IpPolicy) -> Self {
        self.ip_policy = ip_policy;
        self.http = Mutex::new(None);
        self
    }

    #[doc = r" Permits loopback and private resolved IP addresses for an explicit local endpoint."]
    #[must_use]
    pub fn allow_private_loopback(self) -> Self {
        self.with_ip_policy(IpPolicy::AllowPrivateLoopback)
    }

    #[doc = "Uses an explicit `SOCKS5h` proxy for onion targets, resolving their names remotely."]
    #[doc = "# Errors"]
    #[doc = "Returns [`Error::InvalidProxy`] or [`Error::ClientBuild`] if the proxy is not a valid `SOCKS5h` URL."]
    pub fn with_proxy(mut self, proxy: Option<url::Url>) -> Result<Self, Error> {
        self.proxy = proxy.map(build_socks5h_proxy).transpose()?.map(Box::new);
        self.http = Mutex::new(None);
        Ok(self)
    }

    #[doc = "Parses and uses an explicit `SOCKS5h` proxy URL string for onion targets."]
    #[doc = "# Errors"]
    #[doc = "Returns URL parsing, proxy validation, or client-setup errors without making network requests."]
    pub fn with_socks5h_proxy(mut self, proxy: Option<&str>) -> Result<Self, Error> {
        self.set_socks5h_proxy(proxy)?;
        Ok(self)
    }

    #[doc = "Replaces the optional `SOCKS5h` proxy configuration in place and resets the cached client."]
    #[doc = "# Errors"]
    #[doc = "Returns URL parsing, proxy validation, or client-setup errors without making network requests."]
    pub fn set_socks5h_proxy(&mut self, proxy: Option<&str>) -> Result<(), Error> {
        self.proxy = proxy.map(parse_socks5h_proxy).transpose()?.map(Box::new);
        self.http = Mutex::new(None);
        Ok(())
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

    #[doc = r" The post-DNS IP address policy enforced by this fetcher."]
    #[must_use]
    pub const fn ip_policy(&self) -> IpPolicy {
        self.ip_policy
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
    #[doc = r" Returns setup, Tor proxy, SSRF IP policy, DNS, transfer, timeout, or response-size failures."]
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
        self.execute_with_limit_cancellable(deadline, max_bytes, &never_cancelled, request)
    }

    #[doc = r" Send one cancellable request and retain its exact bounded response."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`Error::Cancelled`] when `is_cancelled` triggers before or during body reads,"]
    #[doc = r" plus the same failures as [`Self::execute`]."]
    pub fn execute_cancellable(
        &self,
        deadline: Instant,
        is_cancelled: CancelCheck<'_>,
        request: impl FnOnce(&blocking::Client) -> blocking::RequestBuilder,
    ) -> Result<Reply, Error> {
        self.execute_with_limit_cancellable(
            deadline,
            self.limits.max_response_bytes(),
            is_cancelled,
            request,
        )
    }

    #[doc = r" Like [`Self::execute_cancellable`], retaining at most `max_bytes` of the response body."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`Error::Cancelled`] when `is_cancelled` triggers before or during body reads,"]
    #[doc = r" plus the same failures as [`Self::execute`]."]
    pub fn execute_with_limit_cancellable(
        &self,
        deadline: Instant,
        max_bytes: usize,
        is_cancelled: CancelCheck<'_>,
        request: impl FnOnce(&blocking::Client) -> blocking::RequestBuilder,
    ) -> Result<Reply, Error> {
        ensure_not_cancelled(is_cancelled)?;
        let http = self.http_client(deadline)?;
        ensure_not_cancelled(is_cancelled)?;
        let built = request(&http)
            .timeout(remaining(deadline)?)
            .build()
            .map_err(|source| Error::from_send(source, deadline))?;
        self.validate_request_url(built.url())?;
        ensure_not_cancelled(is_cancelled)?;
        let response = http
            .execute(built)
            .map_err(|source| Error::from_send(source, deadline))?;
        ensure_unexpired(deadline)?;
        ensure_not_cancelled(is_cancelled)?;
        retain_cancellable(response, deadline, max_bytes, is_cancelled)
    }

    fn validate_request_url(&self, url: &reqwest::Url) -> Result<(), Error> {
        if url.host_str().is_some_and(is_onion) && self.proxy.is_none() {
            return Err(Error::TorProxyRequired);
        }
        if !self.root.matches_url(url) {
            return Err(Error::InvalidEndpoint);
        }
        Ok(())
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
        let builder = if is_onion(target.dns_host) {
            let proxy = self.proxy.as_ref().ok_or(Error::TorProxyRequired)?;
            builder.proxy((**proxy).clone())
        } else {
            let addresses = clams_dns::resolve_all(target.dns_host, target.port, deadline)
                .map_err(Error::Dns)?;
            ensure_unexpired(deadline)?;
            validate_resolved_addresses(&addresses, self.ip_policy)?;
            builder
                .resolve_to_addrs(target.host, &addresses)
                .dns_resolver(Arc::new(RejectUnpinnedDns))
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
                Error::client_build(source)
            }
        })?;
        ensure_unexpired(deadline)?;
        Ok(http)
    }
}

const fn never_cancelled() -> bool {
    false
}

struct RejectUnpinnedDns;

impl dns::Resolve for RejectUnpinnedDns {
    fn resolve(&self, _name: dns::Name) -> dns::Resolving {
        let error: Box<dyn std::error::Error + Send + Sync> =
            Box::new(Error::Dns(clams_dns::Error::Unavailable));
        Box::pin(std::future::ready(Err(error)))
    }
}

