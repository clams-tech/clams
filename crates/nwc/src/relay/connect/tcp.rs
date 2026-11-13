#![doc = "Deadline-bound relay dialing with SOCKS5 for onion targets and direct DNS for clearnet."]

use super::stopped_connect;
use crate::relay::{
    config::RelayConnectRequest,
    dns,
    error::{RelayConnectFailure, RelayConnectFailureKind},
    wire::wait,
};
use clams_source::nwc::RelayEndpoint;
use std::{net::SocketAddr, time::Duration};
use tokio::{net::TcpStream, time::Instant};
use tokio_socks::tcp::Socks5Stream;

const DNS_SECONDS: u64 = 5;

pub(super) async fn connect(
    endpoint: &RelayEndpoint,
    request: &RelayConnectRequest<'_>,
    started: Instant,
) -> Result<TcpStream, RelayConnectFailure> {
    if let Some(proxy) = request
        .proxy
        .filter(|_| clams_source::proxy::is_onion(endpoint.host()))
    {
        let host = proxy.host();
        let stream = stopped_connect(
            wait(
                request.deadline,
                request.cancel,
                Socks5Stream::connect(
                    (host.as_str(), proxy.port()),
                    (endpoint.host(), endpoint.port()),
                ),
            )
            .await,
            RelayConnectFailureKind::Tcp,
        )?;
        return Ok(stream.into_inner());
    }
    let dns_deadline = started
        .checked_add(Duration::from_secs(DNS_SECONDS))
        .map_or(request.deadline, |bounded| bounded.min(request.deadline));
    let addresses = stopped_connect(
        wait(dns_deadline, request.cancel, dns::resolve(endpoint)).await,
        RelayConnectFailureKind::Dns,
    )?;
    stopped_connect(
        wait(request.deadline, request.cancel, dial(&addresses)).await,
        RelayConnectFailureKind::Tcp,
    )
}

#[derive(Debug, thiserror::Error)]
enum DialError {
    #[error("no relay address was resolved")]
    NoAddress,
    #[error("every relay address refused TCP")]
    Refused(#[source] std::io::Error),
}

async fn dial(addresses: &[SocketAddr]) -> Result<TcpStream, DialError> {
    let mut last = DialError::NoAddress;
    for address in addresses {
        match TcpStream::connect(address).await {
            Ok(stream) => return Ok(stream),
            Err(error) => last = DialError::Refused(error),
        }
    }
    Err(last)
}
