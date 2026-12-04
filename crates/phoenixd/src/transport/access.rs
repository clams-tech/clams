#![doc = r" Endpoint, credential, trust and limits bundle needed to build a phoenixd client."]
use std::fmt;

use clams_http::{Setup, Tls};

use crate::{AssertedLimitedAccessCredential, Endpoint, Limits, Trust};

use super::Error;

#[doc = r" Validated local material for one Phoenixd client, before lazy HTTP setup."]
pub struct ClientAccess {
    pub(super) setup: Setup,
    pub(super) credential: AssertedLimitedAccessCredential,
}

impl ClientAccess {
    #[doc = r" Validate the local endpoint credential assertion and certificate input."]
    #[doc = r""]
    #[doc = r" Phoenixd's limited-access scope remains a caller assertion. This builds"]
    #[doc = r" no HTTP client and performs no DNS lookup or connection."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the same endpoint, credential, limits, or certificate error as"]
    #[doc = r" the HTTP client constructor."]
    pub fn new(
        endpoint: Endpoint,
        credential: AssertedLimitedAccessCredential,
        limits: Limits,
        trust: Trust<'_>,
    ) -> Result<Self, Error> {
        let tls = Tls::from_trust(trust, crate::MAX_TLS_PEM_BYTES)?;
        let setup = Setup::new(endpoint.0, limits.0, tls).allow_private_loopback();
        Ok(Self { setup, credential })
    }
}

impl fmt::Debug for ClientAccess {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("ClientAccess(<redacted>)")
    }
}
