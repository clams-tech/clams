#![doc = " Numeric socket connector retaining the original TLS URI authority."]

use std::{
    io,
    net::SocketAddr,
    sync::Arc,
    task::{Context, Poll},
    time::Duration,
};

use hyper_util::client::legacy::connect::{HttpConnector, dns::Name};
use rustls::client::danger::ServerCertVerifier;
use tonic::transport::{Channel, ClientTlsConfig, Endpoint};
use tower_service::Service;

use super::failure::Failure;

type AddressIterator = std::vec::IntoIter<SocketAddr>;

#[derive(Clone)]
struct PreparedResolver {
    expected_host: String,
    addresses: Arc<[SocketAddr]>,
}

impl Service<Name> for PreparedResolver {
    type Response = AddressIterator;
    type Error = io::Error;
    type Future = std::future::Ready<Result<Self::Response, Self::Error>>;

    fn poll_ready(&mut self, _context: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, name: Name) -> Self::Future {
        if !name.to_string().eq_ignore_ascii_case(&self.expected_host) {
            return std::future::ready(Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "prepared gRPC origin changed",
            )));
        }
        let addresses = Vec::from(self.addresses.as_ref());
        std::future::ready(Ok(addresses.into_iter()))
    }
}

pub(super) async fn connect(
    address: &str,
    expected_host: &str,
    addresses: Vec<SocketAddr>,
    timeout: Duration,
    verifier: Option<Arc<dyn ServerCertVerifier>>,
) -> Result<Channel, Failure> {
    let resolver = PreparedResolver {
        expected_host: expected_host.to_owned(),
        addresses: addresses.into(),
    };
    let mut connector = HttpConnector::new_with_resolver(resolver);
    connector.set_connect_timeout(Some(timeout));
    connector.enforce_http(false);

    let endpoint = Endpoint::from_shared(address.to_owned())
        .map_err(Failure::Endpoint)?
        .connect_timeout(timeout);
    let endpoint = match verifier {
        Some(verifier) => endpoint
            .tls_config_with_verifier(ClientTlsConfig::new(), verifier)
            .map_err(Failure::TlsConfig)?,
        None => endpoint
            .tls_config(ClientTlsConfig::new().with_webpki_roots())
            .map_err(Failure::TlsConfig)?,
    };
    endpoint
        .connect_with_connector(connector)
        .await
        .map_err(Failure::Channel)
}
