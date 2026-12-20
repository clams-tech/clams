#![doc = "Dials every resolved Commando peer address, and every resolved Tor proxy address for an onion peer."]

use super::{CommandoEndpoint, CommandoError};
use lnsocket::LNSocket;
use lnsocket::bitcoin::secp256k1::{SecretKey, rand};
use std::net::{IpAddr, SocketAddr};
use std::time::Instant;

pub(super) fn resolved_addresses(
    host: &str,
    port: u16,
    deadline: Instant,
) -> Result<Vec<SocketAddr>, CommandoError> {
    clams_dns::resolve_all(host, port, deadline).map_err(super::map_dns_error)
}

pub(super) async fn connect(
    endpoint: &CommandoEndpoint,
    addresses: &[SocketAddr],
) -> Result<LNSocket, CommandoError> {
    let mut last = CommandoError::Transport;
    for address in addresses {
        match connect_one(endpoint, *address).await {
            Ok(socket) => return Ok(socket),
            Err(error) => last = error,
        }
    }
    Err(last)
}

async fn connect_one(
    endpoint: &CommandoEndpoint,
    address: SocketAddr,
) -> Result<LNSocket, CommandoError> {
    let secret = SecretKey::new(&mut rand::thread_rng());
    if crate::is_onion_host(endpoint.host()) {
        LNSocket::connect_and_init_with_tor_config(
            secret,
            endpoint.node_id(),
            &format!("{}:{}", endpoint.host(), endpoint.port()),
            Some(lnsocket::TorConfig::new(
                socks_host(address),
                address.port(),
            )),
        )
        .await
        .or(Err(CommandoError::Transport))
    } else {
        LNSocket::connect_and_init(secret, endpoint.node_id(), &address.to_string())
            .await
            .or(Err(CommandoError::Transport))
    }
}

fn socks_host(address: SocketAddr) -> String {
    match address.ip() {
        IpAddr::V4(ip) => ip.to_string(),
        IpAddr::V6(ip) => format!("[{ip}]"),
    }
}
