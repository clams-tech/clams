#![doc = r" Caller-bounded DNS lookup backed by one process-owned worker."]
#![doc = r""]
#![doc = r" An operating-system lookup cannot be cancelled portably. This crate bounds"]
#![doc = r" callers, worker threads, queued lookups, query bytes, and returned addresses;"]
#![doc = r" an active operating-system lookup may continue until the resolver returns."]

mod resolver;

use std::net::SocketAddr;
use std::time::Instant;

#[doc = r" Maximum UTF-8 bytes accepted for a hostname query."]
pub const MAX_QUERY_BYTES: usize = 253;

#[doc = r" Maximum resolver addresses accepted and returned for one lookup."]
pub const MAX_RESOLVED_ADDRESSES: usize = 16;

#[doc = r" Closed failures from input validation, deadline handling, and the bounded worker."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    #[doc = r" Hostname or port input is empty, malformed, or outside the accepted bounds."]
    InvalidInput,
    #[doc = r" The caller deadline elapsed before a lookup result could be returned."]
    Expired,
    #[doc = r" The single queued lookup slot is occupied by another request."]
    Busy,
    #[doc = r" The resolver returned more addresses than the configured result cap."]
    TooManyAddresses,
    #[doc = r" The process-owned resolver worker could not be started."]
    Startup,
    #[doc = r" Name resolution failed, returned no addresses, or returned an unexpected port."]
    Lookup,
    #[doc = r" The resolver worker or its request channel is no longer available."]
    Unavailable,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::InvalidInput => "DNS query input is invalid",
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

#[doc = r" Resolve one host under a single caller deadline, returning the first address."]
#[doc = r""]
#[doc = r" Literal IP addresses bypass the worker but still validate the port, input,"]
#[doc = r" and deadline. Hostname lookups use one process-lived worker and one queued"]
#[doc = r" slot. Callers return at their deadline even if an operating-system lookup is"]
#[doc = r" still active; that lookup remains owned by the worker and is never detached"]
#[doc = r" per request."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns [`Error::InvalidInput`] for malformed host or port values,"]
#[doc = r" [`Error::Expired`] when the deadline is reached, [`Error::Busy`] when the"]
#[doc = r" bounded queue is full, and explicit worker, resolver, or result-bound errors."]
pub fn resolve(host: &str, port: u16, deadline: Instant) -> Result<SocketAddr, Error> {
    resolver::resolve(host, port, deadline)
}

#[doc = r" Resolve one host under a single caller deadline, returning all bounded addresses in order."]
#[doc = r""]
#[doc = r" Literal IP addresses bypass the worker. Hostname lookups share the same"]
#[doc = r" process-lived bounded resolver as [`resolve`]. The result has at most"]
#[doc = r" [`MAX_RESOLVED_ADDRESSES`] addresses so a transport can try each address"]
#[doc = r" without performing another DNS lookup."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns the same validation, deadline, worker, resolver, and result-bound"]
#[doc = r" errors as [`resolve`]."]
pub fn resolve_all(host: &str, port: u16, deadline: Instant) -> Result<Vec<SocketAddr>, Error> {
    resolver::resolve_all(host, port, deadline)
}
