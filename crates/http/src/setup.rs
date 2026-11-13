#![doc = r" Fetcher construction inputs: root, trust, credentials and limits."]
use crate::{ApiRoot, Fetcher, Limits, Tls};

#[doc = r" Validated local endpoint, bounds, and TLS material, before lazy HTTP setup."]
pub struct Setup {
    root: ApiRoot,
    limits: Limits,
    tls: Tls,
}

impl Setup {
    #[doc = r" Combine validated parts."]
    #[must_use]
    pub const fn new(root: ApiRoot, limits: Limits, tls: Tls) -> Self {
        Self { root, limits, tls }
    }

    #[doc = r" Consume the material into the lazy fetcher; DNS and HTTP setup stay deferred."]
    #[must_use]
    pub fn into_fetcher(self) -> Fetcher {
        Fetcher::new(self.root, self.limits, self.tls)
    }
}
