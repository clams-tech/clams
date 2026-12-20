#![doc = r" Caller-bounded DNS lookup backed by a small pool of process-owned workers."]
#![doc = r""]
#![doc = r" An operating-system lookup cannot be cancelled portably. This crate bounds"]
#![doc = r" callers, worker threads, queued lookups, query bytes, and returned addresses;"]
#![doc = r" an active operating-system lookup may continue until the resolver returns."]
#![doc = r" Onion hostnames are rejected before any worker or operating-system resolver"]
#![doc = r" is contacted."]

mod resolver;

use std::net::SocketAddr;
use std::time::Instant;

#[doc = r" Maximum UTF-8 bytes accepted for a hostname query."]
pub const MAX_QUERY_BYTES: usize = 253;

#[doc = r" Maximum resolver addresses accepted and returned for one lookup."]
pub const MAX_RESOLVED_ADDRESSES: usize = 16;

#[doc = r" Closed failures from input validation, deadline handling, and the bounded worker pool."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    #[doc = r" Hostname or port input is empty, malformed, or outside the accepted bounds."]
    InvalidInput,
    #[doc = r" Onion hostnames are never resolved through local DNS."]
    OnionAddressBlocked,
    #[doc = r" The caller deadline elapsed before a lookup result could be returned."]
    Expired,
    #[doc = r" The bounded queued lookup capacity is occupied by other requests."]
    Busy,
    #[doc = r" The resolver returned more addresses than the configured result cap."]
    TooManyAddresses,
    #[doc = r" The process-owned resolver worker pool could not be started."]
    Startup,
    #[doc = r" Name resolution failed, returned no addresses, or returned an unexpected port."]
    Lookup,
    #[doc = r" The resolver worker pool or its request channel is no longer available."]
    Unavailable,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::InvalidInput => "DNS query input is invalid",
            Self::OnionAddressBlocked => "onion addresses cannot be resolved via local DNS",
            Self::Expired => "DNS lookup deadline expired",
            Self::Busy => "DNS resolver capacity is busy",
            Self::TooManyAddresses => "DNS response exceeded the address limit",
            Self::Startup => "DNS resolver worker could not start",
            Self::Lookup => "DNS lookup failed",
            Self::Unavailable => "DNS resolver worker is unavailable",
        })
    }
}

impl std::error::Error for Error {}

#[doc = r" Resolve one host under a single caller deadline, returning every bounded address in order."]
#[doc = r""]
#[doc = r" Literal IP addresses bypass the worker pool but still validate the port, input,"]
#[doc = r" and deadline. Onion hostnames are rejected immediately without contacting any"]
#[doc = r" worker. Hostname lookups share a process-lived bounded worker pool and bounded"]
#[doc = r" queue. Callers return at their deadline even if an operating-system lookup is"]
#[doc = r" still active; that lookup remains owned by its worker and is never detached"]
#[doc = r" per request. The result has at most [`MAX_RESOLVED_ADDRESSES`] addresses."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns [`Error::InvalidInput`] for malformed host or port values,"]
#[doc = r" [`Error::OnionAddressBlocked`] for `.onion` hostnames,"]
#[doc = r" [`Error::Expired`] when the deadline is reached, [`Error::Busy`] when the"]
#[doc = r" bounded queue is full, and explicit worker, resolver, or result-bound errors."]
pub fn resolve_all(host: &str, port: u16, deadline: Instant) -> Result<Vec<SocketAddr>, Error> {
    resolver::resolve_all(host, port, deadline)
}
