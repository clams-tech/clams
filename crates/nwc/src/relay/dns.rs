#![doc = r" Strict relay hostname resolution with a bounded address count."]
use clams_source::nwc::RelayEndpoint;
use hickory_resolver::{
    ResolveError, Resolver,
    config::{
        LookupIpStrategy, NameServerConfigGroup, ResolveHosts, ResolverConfig, ResolverOpts,
        ServerOrderingStrategy,
    },
    name_server::TokioConnectionProvider,
};
use std::net::{IpAddr, SocketAddr};
use tokio::task::JoinError;

const MAX_RESOLVED_ADDRESSES: usize = 8;

#[derive(Debug, thiserror::Error)]
pub(crate) enum DnsError {
    #[error("system DNS configuration task failed")]
    Task(#[source] JoinError),
    #[error("system DNS configuration is unavailable")]
    SystemConfig(#[source] ResolveError),
    #[error("system DNS configuration has no name server")]
    NoNameServer,
    #[error("DNS lookup failed")]
    Lookup(#[source] ResolveError),
    #[error("DNS lookup returned no address")]
    NoAddress,
}

pub(crate) async fn resolve(endpoint: &RelayEndpoint) -> Result<Vec<SocketAddr>, DnsError> {
    if let Ok(ip) = endpoint.host().parse::<IpAddr>() {
        return Ok(vec![SocketAddr::new(ip, endpoint.port())]);
    }

    let (system, _) = tokio::task::spawn_blocking(hickory_resolver::system_conf::read_system_conf)
        .await
        .map_err(DnsError::Task)?
        .map_err(DnsError::SystemConfig)?;
    let first = system
        .name_servers()
        .first()
        .ok_or(DnsError::NoNameServer)?
        .clone();
    let config =
        ResolverConfig::from_parts(None, Vec::new(), NameServerConfigGroup::from(vec![first]));
    let options = strict_options();
    let mut builder = Resolver::builder_with_config(config, TokioConnectionProvider::default());
    *builder.options_mut() = options;
    let resolver = builder.build();
    let absolute = format!("{}.", endpoint.host().trim_end_matches('.'));
    let lookup = resolver
        .lookup_ip(absolute)
        .await
        .map_err(DnsError::Lookup)?;
    let mut addresses = Vec::with_capacity(MAX_RESOLVED_ADDRESSES);
    for ip in lookup.iter() {
        let address = SocketAddr::new(ip, endpoint.port());
        if !addresses.contains(&address) {
            addresses.push(address);
            if addresses.len() == MAX_RESOLVED_ADDRESSES {
                break;
            }
        }
    }
    drop(lookup);
    drop(resolver);
    (!addresses.is_empty())
        .then_some(addresses)
        .ok_or(DnsError::NoAddress)
}

pub(crate) fn strict_options() -> ResolverOpts {
    let mut options = ResolverOpts::default();
    options.attempts = 0;
    options.cache_size = 0;
    options.use_hosts_file = ResolveHosts::Never;
    options.num_concurrent_reqs = 1;
    options.try_tcp_on_error = false;
    options.ip_strategy = LookupIpStrategy::Ipv4AndIpv6;
    options.server_ordering_strategy = ServerOrderingStrategy::UserProvidedOrder;
    options.preserve_intermediates = false;
    options
}
