#![doc = "Builds the Electrum TLS client configuration."]

use crate::{Error, transport::Connection};
use clams_source::proxy::TorProxy;
use rustls::{
    CertificateError, ClientConfig, DigitallySignedStruct, RootCertStore, SignatureScheme,
    client::{
        danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
        verify_server_name,
    },
    crypto::{self, WebPkiSupportedAlgorithms, ring},
    pki_types::{CertificateDer, ServerName, UnixTime, pem::PemObject},
    server::ParsedCertificate,
};
use std::{sync::Arc, time::Instant};

pub(super) fn public_roots() -> Arc<ClientConfig> {
    let roots = public_root_store();
    let config = ClientConfig::builder()
        .with_root_certificates(roots)
        .with_no_client_auth();
    Arc::new(config)
}

fn public_root_store() -> RootCertStore {
    drop(rustls::crypto::ring::default_provider().install_default());
    RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned())
}

#[doc = "Decodes a PEM CA certificate, retaining only its validated DER bytes."]
#[doc = "# Errors"]
#[doc = "Rejects a missing, malformed, unusable or ambiguous CA certificate."]
pub fn read_ca(pem: &[u8]) -> Result<Vec<u8>, Error> {
    let mut certificates = CertificateDer::pem_slice_iter(pem);
    let certificate = certificates
        .next()
        .ok_or(Error::InvalidCa)?
        .map_err(Error::InvalidCa.redacting())?;
    if certificates.next().is_some() {
        return Err(Error::InvalidCa);
    }
    RootCertStore::empty()
        .add(certificate.clone())
        .map_err(Error::InvalidCa.redacting())?;
    Ok(certificate.to_vec())
}

#[doc = "Builds normal TLS verification with one additional DER trust anchor."]
#[doc = "# Errors"]
#[doc = "Rejects a malformed trust anchor."]
pub fn with_ca(certificate: &[u8]) -> Result<ClientConfig, Error> {
    let mut roots = public_root_store();
    roots
        .add(CertificateDer::from(certificate))
        .map_err(Error::InvalidCa.redacting())?;
    Ok(ClientConfig::builder()
        .with_root_certificates(roots)
        .with_no_client_auth())
}

#[doc = "Builds TLS verification for the exact saved leaf, with hostname and handshake signature checks."]
#[must_use]
pub fn with_leaf(leaf: &[u8]) -> ClientConfig {
    leaf_config(Some(CertificateDer::from(leaf.to_vec())))
}

#[doc = "Obtains the leaf from a TLS handshake without sending any application data."]
#[doc = "# Errors"]
#[doc = "Rejects an invalid endpoint, name or handshake, or a connection past its deadline."]
pub fn presented_leaf(
    endpoint: &str,
    proxy: Option<&TorProxy>,
    deadline: Instant,
) -> Result<Vec<u8>, Error> {
    let config = Arc::new(leaf_config(None));
    Connection::presented_leaf(endpoint, &config, proxy, deadline)
}

fn leaf_config(expected: Option<CertificateDer<'static>>) -> ClientConfig {
    let provider = ring::default_provider();
    let verifier = LeafVerifier {
        expected,
        algorithms: provider.signature_verification_algorithms,
    };
    drop(provider.install_default());
    ClientConfig::builder()
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(verifier))
        .with_no_client_auth()
}

struct LeafVerifier {
    expected: Option<CertificateDer<'static>>,
    algorithms: WebPkiSupportedAlgorithms,
}

impl std::fmt::Debug for LeafVerifier {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("LeafVerifier")
            .finish_non_exhaustive()
    }
}

impl ServerCertVerifier for LeafVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        if self
            .expected
            .as_ref()
            .is_some_and(|expected| expected.as_ref() != end_entity.as_ref())
        {
            return Err(rustls::Error::InvalidCertificate(
                CertificateError::ApplicationVerificationFailure,
            ));
        }
        verify_server_name(&ParsedCertificate::try_from(end_entity)?, server_name)?;
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        crypto::verify_tls12_signature(message, cert, signature, &self.algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        crypto::verify_tls13_signature(message, cert, signature, &self.algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algorithms.supported_schemes()
    }
}
