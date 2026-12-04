#![doc = r" Strict relay hostname resolution via `clams-dns` with a bounded address count."]
use std::{
    net::{IpAddr, SocketAddr},
    time::Instant as StdInstant,
};

use tokio::time::Instant;

const MAX_RESOLVED_ADDRESSES: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum DnsError {
    #[error("onion relay requires an explicit SOCKS5h Tor proxy")]
    OnionAddressBlocked,
    #[error("DNS lookup deadline expired")]
    Expired,
    #[error("DNS lookup task failed")]
    Task,
    #[error("DNS lookup failed")]
    Lookup(#[source] clams_dns::Error),
}

pub(crate) fn is_onion_host(host: &str) -> bool {
    let unbracketed = host
        .strip_prefix('[')
        .and_then(|inner| inner.strip_suffix(']'))
        .unwrap_or(host);
    clams_source::proxy::is_onion(unbracketed.trim_end_matches('.'))
}

pub(crate) async fn resolve_host(
    host: &str,
    port: u16,
    deadline: Instant,
) -> Result<Vec<SocketAddr>, DnsError> {
    if is_onion_host(host) {
        return Err(DnsError::OnionAddressBlocked);
    }
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        return Err(DnsError::Expired);
    }
    let std_deadline = StdInstant::now()
        .checked_add(remaining)
        .ok_or(DnsError::Expired)?;
    if let Ok(ip) = host.parse::<IpAddr>() {
        return Ok(vec![SocketAddr::new(ip, port)]);
    }
    let owned_host = host.to_owned();
    let mut addresses = tokio::task::spawn_blocking(move || {
        clams_dns::resolve_all(&owned_host, port, std_deadline)
    })
    .await
    .or(Err(DnsError::Task))?
    .map_err(map_dns_error)?;
    addresses.truncate(MAX_RESOLVED_ADDRESSES);
    Ok(addresses)
}

const fn map_dns_error(error: clams_dns::Error) -> DnsError {
    match error {
        clams_dns::Error::OnionAddressBlocked => DnsError::OnionAddressBlocked,
        clams_dns::Error::Expired => DnsError::Expired,
        clams_dns::Error::InvalidInput
        | clams_dns::Error::Busy
        | clams_dns::Error::TooManyAddresses
        | clams_dns::Error::Startup
        | clams_dns::Error::Lookup
        | clams_dns::Error::Unavailable
        | _ => DnsError::Lookup(error),
    }
}
