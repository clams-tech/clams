#![doc = r" Endpoint, rune, trust and limits bundle needed to build a CLN REST client."]
use std::fmt;

use clams_http::{Setup, Tls};

use crate::{ClnRuneCredential, Endpoint, Limits, Trust};

use super::Error;

#[doc = r" Validated local material for one CLN REST client, before lazy HTTP setup."]
pub struct RestAccess {
    pub(super) setup: Setup,
    pub(super) credential: ClnRuneCredential,
}

impl RestAccess {
    #[doc = r" Validate the local endpoint credential and explicit certificate input."]
    #[doc = r""]
    #[doc = r" This constructs no HTTP client, performs no DNS lookup, and opens no"]
    #[doc = r" connection. A certificate's DER is parsed before it is retained."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the same endpoint, limits, or certificate error as the REST"]
    #[doc = r" client constructor."]
    pub fn new(
        endpoint: Endpoint,
        credential: ClnRuneCredential,
        limits: Limits,
        trust: Trust<'_>,
    ) -> Result<Self, Error> {
        let tls = Tls::from_trust(trust, crate::MAX_CLN_TLS_PEM_BYTES)?;
        let setup = Setup::new(endpoint.0, limits.0, tls).allow_private_loopback();
        Ok(Self { setup, credential })
    }
}

impl fmt::Debug for RestAccess {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("RestAccess(<redacted>)")
    }
}
