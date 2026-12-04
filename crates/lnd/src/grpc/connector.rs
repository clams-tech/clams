#![doc = " Numeric socket and `SOCKS5h` connectors retaining the original TLS URI authority."]

use std::{
    future::Future,
    io,
    net::SocketAddr,
    pin::Pin,
    sync::Arc,
    task::{Context, Poll},
    time::Duration,
};

use hyper_util::{
    client::legacy::connect::{HttpConnector, dns::Name},
    rt::TokioIo,
};
use rustls::client::danger::ServerCertVerifier;
use tokio::net::TcpStream;
use tokio_socks::tcp::Socks5Stream;
use tonic::{
    codegen::http::Uri,
    transport::{Channel, ClientTlsConfig, Endpoint},
};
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

#[derive(Clone)]
struct SocksConnector {
    expected_host: String,
    expected_port: u16,
    proxy_addresses: Arc<[SocketAddr]>,
}

impl Service<Uri> for SocksConnector {
    type Response = TokioIo<TcpStream>;
    type Error = io::Error;
    type Future = Pin<Box<dyn Future<Output = Result<Self::Response, Self::Error>> + Send>>;

    fn poll_ready(&mut self, _context: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, uri: Uri) -> Self::Future {
        let host = uri.host().map(str::to_owned);
        let port = uri.port_u16();
        let expected_host = self.expected_host.clone();
        let expected_port = self.expected_port;
        let proxy_addresses = Arc::clone(&self.proxy_addresses);
        Box::pin(async move {
            let Some(host) = host else {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "prepared gRPC origin host missing",
                ));
            };
            if !host.eq_ignore_ascii_case(&expected_host) || port != Some(expected_port) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "prepared gRPC origin changed",
                ));
            }
            let tcp = dial_proxy(&proxy_addresses).await?;
            let socks = Socks5Stream::connect_with_socket(tcp, (host.as_str(), expected_port))
                .await
                .map_err(io::Error::other)?;
            Ok(TokioIo::new(socks.into_inner()))
        })
    }
}

async fn dial_proxy(addresses: &[SocketAddr]) -> io::Result<TcpStream> {
    let mut last_error = io::Error::new(io::ErrorKind::AddrNotAvailable, "no proxy address");
    for address in addresses {
        match TcpStream::connect(address).await {
            Ok(stream) => return Ok(stream),
            Err(error) => last_error = error,
        }
    }
    Err(last_error)
}

pub(super) enum TlsMode {
    Plaintext,
    WebPki,
    Pinned(Arc<dyn ServerCertVerifier>),
}

pub(super) async fn connect(
    address: &str,
    expected_host: &str,
    addresses: Vec<SocketAddr>,
    timeout: Duration,
    tls: TlsMode,
) -> Result<Channel, Failure> {
    let resolver = PreparedResolver {
        expected_host: expected_host.to_owned(),
        addresses: addresses.into(),
    };
    let mut connector = HttpConnector::new_with_resolver(resolver);
    connector.set_connect_timeout(Some(timeout));
    connector.enforce_http(false);

    let endpoint = build_endpoint(address, timeout, tls)?;
    endpoint
        .connect_with_connector(connector)
        .await
        .map_err(Failure::Channel)
}

pub(super) async fn connect_via_socks5(
    address: &str,
    expected_host: &str,
    expected_port: u16,
    proxy_addresses: Vec<SocketAddr>,
    timeout: Duration,
    tls: TlsMode,
) -> Result<Channel, Failure> {
    let connector = SocksConnector {
        expected_host: expected_host.to_owned(),
        expected_port,
        proxy_addresses: proxy_addresses.into(),
    };
    let endpoint = build_endpoint(address, timeout, tls)?;
    endpoint
        .connect_with_connector(connector)
        .await
        .map_err(Failure::Channel)
}

const HTTP2_STREAM_WINDOW_BYTES: u32 = 4 * 1024 * 1024;
const HTTP2_CONNECTION_WINDOW_BYTES: u32 = 8 * 1024 * 1024;

fn build_endpoint(address: &str, timeout: Duration, tls: TlsMode) -> Result<Endpoint, Failure> {
    let endpoint = Endpoint::from_shared(address.to_owned())
        .map_err(Failure::Endpoint)?
        .connect_timeout(timeout)
        .tcp_nodelay(true)
        .initial_stream_window_size(Some(HTTP2_STREAM_WINDOW_BYTES))
        .initial_connection_window_size(Some(HTTP2_CONNECTION_WINDOW_BYTES));
    match tls {
        TlsMode::Plaintext => Ok(endpoint),
        TlsMode::Pinned(verifier) => endpoint
            .tls_config_with_verifier(ClientTlsConfig::new(), verifier)
            .map_err(Failure::TlsConfig),
        TlsMode::WebPki => endpoint
            .tls_config(ClientTlsConfig::new().with_webpki_roots())
            .map_err(Failure::TlsConfig),
    }
}
