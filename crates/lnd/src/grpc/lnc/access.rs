#![doc = r" Pairing, trust and limits bundle needed to build an LNC gRPC client."]
use std::{fmt, sync::Arc};

use super::super::types::{
    GrpcError, GrpcLimits, LncPairingCredentials, canonical_lnc_server_host,
};
use super::LncGrpcClient;

#[doc = " Locally validated LNC pairing material, before mailbox resolution or setup."]
pub struct LncAccess {
    pub(super) inner: Access,
}

impl LncAccess {
    #[doc = " Validate the mailbox authority, pairing identity, and selected trust."]
    #[doc = ""]
    #[doc = " Preparation does not resolve or contact the mailbox endpoint. It may be"]
    #[doc = " performed while another Tokio runtime is entered."]
    #[doc = ""]
    #[doc = " # Errors"]
    #[doc = " Rejects endpoint and credential-host disagreement or invalid TLS material."]
    pub fn new(
        endpoint: &str,
        credentials: LncPairingCredentials,
        expected_native: bool,
        limits: GrpcLimits,
        trust: crate::Trust<'_>,
    ) -> Result<Self, GrpcError> {
        Ok(Self {
            inner: Access::new(endpoint, credentials, expected_native, limits, trust)?,
        })
    }
}

impl fmt::Debug for LncAccess {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("LncAccess(<redacted>)")
    }
}

pub(super) struct Access {
    endpoint: String,
    credentials: LncPairingCredentials,
    expected_native: bool,
    limits: GrpcLimits,
    tls_config: Option<Arc<rustls::ClientConfig>>,
}

impl Access {
    pub(super) fn new(
        endpoint: &str,
        credentials: LncPairingCredentials,
        expected_native: bool,
        limits: GrpcLimits,
        trust: crate::Trust<'_>,
    ) -> Result<Self, GrpcError> {
        crate::tls::install_crypto_provider();
        let endpoint = canonical_lnc_server_host(endpoint)?;
        if endpoint != credentials.server_host {
            return Err(GrpcError::InvalidEndpoint);
        }
        let tls_config = match trust {
            crate::Trust::WebPki => None,
            crate::Trust::AdditionalPem(pem) => {
                let certificates = clams_http::parse_pem_bundle(pem, crate::MAX_LND_TLS_PEM_BYTES)?;
                let config = crate::tls::additional_pem_tls(&certificates)?;
                Some(Arc::new(config))
            }
        };
        Ok(Self {
            endpoint,
            credentials,
            expected_native,
            limits,
            tls_config,
        })
    }

    pub(super) fn into_client(self) -> LncGrpcClient {
        LncGrpcClient {
            endpoint: self.endpoint,
            credentials: self.credentials,
            expected_native: self.expected_native,
            limits: self.limits,
            tls_config: self.tls_config,
            authority: Arc::new(()),
            transport: None,
            connected: false,
            authenticated_peer: None,
        }
    }
}
