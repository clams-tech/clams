#![doc = r" Endpoint, macaroon, trust and limits bundle needed to build a gRPC client."]
use std::{fmt, sync::Arc};

use rustls::client::danger::ServerCertVerifier;

use crate::tls::pinned_verifier;

use super::super::types::GrpcEndpoint;
use super::{GrpcClient, GrpcError, GrpcLimits, GrpcMacaroon, GrpcTrust};

#[doc = " Locally validated direct-gRPC material, before runtime or network setup."]
pub struct GrpcAccess {
    pub(super) inner: Access,
}

impl GrpcAccess {
    #[doc = " Validate trust material and retain one bounded macaroon for this origin."]
    #[doc = ""]
    #[doc = " Preparation performs local TLS and credential validation only; DNS and"]
    #[doc = " channel setup remain part of the later prepared-request fetch."]
    #[doc = ""]
    #[doc = " # Errors"]
    #[doc = " Returns a redacted CA or client-setup failure."]
    pub fn new(
        endpoint: &GrpcEndpoint,
        macaroon: GrpcMacaroon,
        limits: GrpcLimits,
        trust: crate::Trust<'_>,
    ) -> Result<Self, GrpcError> {
        Ok(Self {
            inner: Access::new(endpoint, macaroon, limits, trust)?,
        })
    }
}

impl fmt::Debug for GrpcAccess {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("GrpcAccess(<redacted>)")
    }
}

pub(super) struct Access {
    address: String,
    trust: GrpcTrust,
    macaroon: GrpcMacaroon,
    limits: GrpcLimits,
}

impl Access {
    pub(super) fn new(
        endpoint: &GrpcEndpoint,
        macaroon: GrpcMacaroon,
        limits: GrpcLimits,
        trust: crate::Trust<'_>,
    ) -> Result<Self, GrpcError> {
        crate::tls::install_crypto_provider();
        let trust = match trust {
            crate::Trust::WebPki => GrpcTrust::WebPki,
            crate::Trust::AdditionalPem(pem) => {
                let certificates = clams_http::parse_pem_bundle(pem, crate::MAX_LND_TLS_PEM_BYTES)?;
                let verifier: Arc<dyn ServerCertVerifier> = pinned_verifier(&certificates)?;
                GrpcTrust::Pinned(verifier)
            }
            _ => return Err(GrpcError::InvalidCertificateAuthority),
        };
        Ok(Self {
            address: endpoint.address().to_owned(),
            trust,
            macaroon,
            limits,
        })
    }

    pub(super) fn into_client(self) -> GrpcClient {
        GrpcClient {
            address: self.address,
            trust: self.trust,
            macaroon: self.macaroon,
            limits: self.limits,
            proxy: None,
            authority: Arc::new(()),
            channel: std::sync::Mutex::new(None),
        }
    }
}
