#![doc = "Deadline-bound relay dialing with `SOCKS5h` for onion targets and direct DNS for clearnet."]

use super::{connect_failure, stopped_connect};
use crate::relay::{
    config::RelayConnectRequest,
    dns::{self, DnsError, is_onion_host},
    error::{RelayConnectFailure, RelayConnectFailureKind, StopReason},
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
    if is_onion_host(endpoint.host()) {
        let Some(proxy) = request.proxy else {
            return Err(connect_failure(RelayConnectFailureKind::TorProxyRequired));
        };
        let proxy_host = proxy.host();
        let proxy_addresses = resolve_for_dial(&proxy_host, proxy.port(), started, request).await?;
        let tcp = stopped_connect(
            wait(request.deadline, request.cancel, dial(&proxy_addresses)).await,
            RelayConnectFailureKind::Tcp,
        )?;
        let stream = stopped_connect(
            wait(
                request.deadline,
                request.cancel,
                Socks5Stream::connect_with_socket(tcp, (endpoint.host(), endpoint.port())),
            )
            .await,
            RelayConnectFailureKind::Tcp,
        )?;
        return Ok(stream.into_inner());
    }
    let addresses = resolve_for_dial(endpoint.host(), endpoint.port(), started, request).await?;
    stopped_connect(
        wait(request.deadline, request.cancel, dial(&addresses)).await,
        RelayConnectFailureKind::Tcp,
    )
}

async fn resolve_for_dial(
    host: &str,
    port: u16,
    started: Instant,
    request: &RelayConnectRequest<'_>,
) -> Result<Vec<SocketAddr>, RelayConnectFailure> {
    let dns_deadline = started
        .checked_add(Duration::from_secs(DNS_SECONDS))
        .map_or(request.deadline, |bounded| bounded.min(request.deadline));
    match wait(
        dns_deadline,
        request.cancel,
        dns::resolve_host(host, port, dns_deadline),
    )
    .await
    {
        Ok(Ok(addresses)) => Ok(addresses),
        Ok(Err(DnsError::OnionAddressBlocked)) => {
            Err(connect_failure(RelayConnectFailureKind::TorProxyRequired))
        }
        Ok(Err(DnsError::Expired)) | Err(StopReason::Deadline) => {
            Err(connect_failure(RelayConnectFailureKind::Deadline))
        }
        Ok(Err(error)) => {
            Err(connect_failure(RelayConnectFailureKind::Dns).caused_by(Some(Box::new(error))))
        }
        Err(StopReason::Canceled) => Err(connect_failure(RelayConnectFailureKind::Canceled)),
    }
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
