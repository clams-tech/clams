#![doc = r" Relay TLS client configuration and root certificate store."]
use super::config::RelayTrust;
use std::sync::Arc;
use tokio::net::TcpStream;
use tokio_rustls::{
    TlsConnector,
    client::TlsStream,
    rustls,
    rustls::{
        ClientConfig, RootCertStore,
        crypto::ring,
        pki_types::{
            CertificateDer, InvalidDnsNameError, ServerName,
            pem::{Error as PemError, PemObject},
        },
        version::{TLS12, TLS13},
    },
};

#[derive(Debug, thiserror::Error)]
pub(crate) enum TlsError {
    #[error("TLS protocol versions rejected")]
    ProtocolVersions(#[source] rustls::Error),
    #[error("invalid TLS server name")]
    ServerName(#[source] InvalidDnsNameError),
    #[error("TLS handshake failed")]
    Handshake(#[source] std::io::Error),
    #[error("additional root certificate PEM is malformed")]
    RootPem(#[source] PemError),
    #[error("additional root certificate rejected")]
    RootRejected(#[source] rustls::Error),
}

pub(crate) async fn connect(
    stream: TcpStream,
    host: &str,
    trust: &RelayTrust,
) -> Result<TlsStream<TcpStream>, TlsError> {
    let roots = roots(trust)?;
    let provider = Arc::new(ring::default_provider());
    let config = ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&TLS13, &TLS12])
        .map_err(TlsError::ProtocolVersions)?
        .with_root_certificates(roots)
        .with_no_client_auth();
    let server_name = ServerName::try_from(host.to_owned()).map_err(TlsError::ServerName)?;
    TlsConnector::from(Arc::new(config))
        .connect(server_name, stream)
        .await
        .map_err(TlsError::Handshake)
}

fn roots(trust: &RelayTrust) -> Result<RootCertStore, TlsError> {
    let mut roots = RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    if let RelayTrust::WebPkiWithAdditional(pem) = trust {
        for certificate in CertificateDer::pem_slice_iter(pem.bytes()) {
            roots
                .add(certificate.map_err(TlsError::RootPem)?)
                .map_err(TlsError::RootRejected)?;
        }
    }
    Ok(roots)
}
