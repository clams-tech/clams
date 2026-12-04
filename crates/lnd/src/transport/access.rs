#![doc = r" Endpoint, macaroon, trust and limits bundle needed to build an LND REST client."]
use std::fmt;

use clams_http::{Setup, Tls};

use crate::{Endpoint, Limits, LndMacaroonCredential, Trust};

use super::Error;

#[doc = r" Validated local material for one LND REST client, before lazy HTTP setup."]
pub struct RestAccess {
    pub(super) setup: Setup,
    pub(super) credential: LndMacaroonCredential,
}

impl RestAccess {
    #[doc = r" Validate the local endpoint credential and explicit certificate input."]
    #[doc = r""]
    #[doc = r" This constructs no HTTP client and performs no DNS lookup or connection."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the same endpoint, limits, credential, or certificate error as"]
    #[doc = r" the REST client constructor."]
    pub fn new(
        endpoint: Endpoint,
        credential: LndMacaroonCredential,
        limits: Limits,
        trust: Trust<'_>,
    ) -> Result<Self, Error> {
        crate::tls::install_crypto_provider();
        let tls = match trust {
            Trust::WebPki => Tls::WebPki,
            Trust::AdditionalPem(pem) => {
                let certificates = clams_http::parse_pem_bundle(pem, crate::MAX_LND_TLS_PEM_BYTES)?;
                Tls::Preconfigured(Box::new(crate::tls::additional_pem_tls(&certificates)?))
            }
            _ => return Err(Error::InvalidCertificateAuthority),
        };
        let setup = Setup::new(endpoint.0, limits.0, tls).allow_private_loopback();
        Ok(Self { setup, credential })
    }
}

impl fmt::Debug for RestAccess {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("RestAccess(<redacted>)")
    }
}
