#![doc = r" Fetcher construction inputs: root, trust, credentials, proxy, IP policy and limits."]
use crate::{ApiRoot, BodyEncoding, Error, Fetcher, IpPolicy, Limits, Tls};

#[doc = r" Validated local endpoint, bounds, and TLS material, before lazy HTTP setup."]
pub struct Setup {
    root: ApiRoot,
    limits: Limits,
    tls: Tls,
    proxy: Option<url::Url>,
    encoding: BodyEncoding,
    ip_policy: IpPolicy,
}

impl Setup {
    #[doc = r" Combine validated parts."]
    #[must_use]
    pub const fn new(root: ApiRoot, limits: Limits, tls: Tls) -> Self {
        Self {
            root,
            limits,
            tls,
            proxy: None,
            encoding: BodyEncoding::Exact,
            ip_policy: IpPolicy::PublicOnly,
        }
    }

    #[doc = r" Configure response body decoding on the resulting fetcher."]
    #[must_use]
    pub const fn with_body_encoding(mut self, encoding: BodyEncoding) -> Self {
        self.encoding = encoding;
        self
    }

    #[doc = r" Configure the post-DNS IP address policy on the resulting fetcher."]
    #[must_use]
    pub const fn with_ip_policy(mut self, ip_policy: IpPolicy) -> Self {
        self.ip_policy = ip_policy;
        self
    }

    #[doc = r" Permit loopback and private IP resolutions on the resulting fetcher."]
    #[must_use]
    pub const fn allow_private_loopback(self) -> Self {
        self.with_ip_policy(IpPolicy::AllowPrivateLoopback)
    }

    #[doc = r" Configure an explicit `SOCKS5h` proxy URL for `.onion` targets."]
    #[must_use]
    pub fn with_proxy(mut self, proxy: Option<url::Url>) -> Self {
        self.proxy = proxy;
        self
    }

    #[doc = r" Consume the material into the lazy fetcher; DNS and HTTP setup stay deferred."]
    #[doc = r""]
    #[doc = r"# Errors"]
    #[doc = r" Returns [`Error::InvalidProxy`] or [`Error::ClientBuild`] when a configured proxy is invalid."]
    pub fn try_into_fetcher(self) -> Result<Fetcher, Error> {
        Fetcher::new(self.root, self.limits, self.tls)
            .with_body_encoding(self.encoding)
            .with_ip_policy(self.ip_policy)
            .with_proxy(self.proxy)
    }

    #[doc = r" Consume the material into the lazy fetcher; DNS and HTTP setup stay deferred."]
    #[must_use]
    pub fn into_fetcher(self) -> Fetcher {
        Fetcher::new(self.root, self.limits, self.tls)
            .with_body_encoding(self.encoding)
            .with_ip_policy(self.ip_policy)
    }
}
