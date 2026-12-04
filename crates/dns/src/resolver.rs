#![doc = r" Deadline-bounded hostname resolution on a bounded concurrent worker pool."]
use crate::{Error, MAX_QUERY_BYTES, MAX_RESOLVED_ADDRESSES};
use std::{
    io,
    net::{IpAddr, SocketAddr, ToSocketAddrs},
    sync::{
        Arc, Mutex, OnceLock,
        mpsc::{self, Receiver, RecvTimeoutError, SyncSender as ReplySender, TrySendError},
    },
    thread,
    time::Instant,
};

#[doc = r" Number of worker threads in the process-owned DNS resolver pool."]
const WORKER_COUNT: usize = 6;

#[doc = r" Maximum queued DNS lookup requests waiting for an available worker."]
const QUEUE_CAPACITY: usize = 16;

type Lookup = dyn Fn(&str, u16) -> Result<Vec<SocketAddr>, Error> + Send + Sync + 'static;

struct Request {
    host: String,
    port: u16,
    deadline: Instant,
    reply: ReplySender<Result<Vec<SocketAddr>, Error>>,
}

struct Resolver {
    requests: mpsc::SyncSender<Request>,
}

static PROCESS_RESOLVER: OnceLock<Result<Resolver, Error>> = OnceLock::new();

pub(super) fn resolve(host: &str, port: u16, deadline: Instant) -> Result<SocketAddr, Error> {
    first_address(resolve_all(host, port, deadline)?)
}

pub(super) fn resolve_all(
    host: &str,
    port: u16,
    deadline: Instant,
) -> Result<Vec<SocketAddr>, Error> {
    let host = validate_host(host, port, deadline)?;
    if let Ok(address) = host.parse::<IpAddr>() {
        ensure_unexpired(deadline)?;
        return Ok(vec![SocketAddr::new(address, port)]);
    }

    resolve_host(process_resolver()?, host, port, deadline)
}

fn process_resolver() -> Result<&'static Resolver, Error> {
    match PROCESS_RESOLVER.get_or_init(|| Resolver::start(os_lookup)) {
        Ok(resolver) => Ok(resolver),
        Err(error) => Err(*error),
    }
}

impl Resolver {
    fn start(lookup: fn(&str, u16) -> Result<Vec<SocketAddr>, Error>) -> Result<Self, Error> {
        let shared: Arc<Lookup> = Arc::new(lookup);
        Self::start_with(&shared)
    }

    fn start_with(lookup: &Arc<Lookup>) -> Result<Self, Error> {
        Self::start_with_bounds(WORKER_COUNT, QUEUE_CAPACITY, lookup)
    }

    fn start_with_bounds(
        worker_count: usize,
        queue_capacity: usize,
        lookup: &Arc<Lookup>,
    ) -> Result<Self, Error> {
        let (requests, receiver) = mpsc::sync_channel(queue_capacity);
        let shared_receiver = Arc::new(Mutex::new(receiver));
        for index in 0..worker_count {
            let worker_receiver = Arc::clone(&shared_receiver);
            let worker_lookup = Arc::clone(lookup);
            thread::Builder::new()
                .name(format!("clams-dns-resolver-{index}"))
                .spawn(move || worker(&worker_receiver, worker_lookup.as_ref()))
                .or(Err(Error::Startup))?;
        }
        Ok(Self { requests })
    }
}

fn resolve_host(
    resolver: &Resolver,
    host: String,
    port: u16,
    deadline: Instant,
) -> Result<Vec<SocketAddr>, Error> {
    let response = submit_host(resolver, host, port, deadline)?;
    wait_response(&response, deadline)
}

fn submit_host(
    resolver: &Resolver,
    host: String,
    port: u16,
    deadline: Instant,
) -> Result<Receiver<Result<Vec<SocketAddr>, Error>>, Error> {
    ensure_unexpired(deadline)?;
    let (reply, response) = mpsc::sync_channel(1);
    let request = Request {
        host,
        port,
        deadline,
        reply,
    };
    resolver
        .requests
        .try_send(request)
        .map_err(|error| match error {
            TrySendError::Full(_) => Error::Busy,
            TrySendError::Disconnected(_) => Error::Unavailable,
        })?;
    Ok(response)
}

fn wait_response(
    response: &Receiver<Result<Vec<SocketAddr>, Error>>,
    deadline: Instant,
) -> Result<Vec<SocketAddr>, Error> {
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        return Err(Error::Expired);
    }
    match response.recv_timeout(remaining) {
        Ok(_) if Instant::now() >= deadline => Err(Error::Expired),
        Ok(result) => result,
        Err(RecvTimeoutError::Timeout) => Err(Error::Expired),
        Err(RecvTimeoutError::Disconnected) => Err(Error::Unavailable),
    }
}

#[doc = r" Replies use a nonblocking send so a caller timeout cannot block the worker."]
fn worker(receiver: &Mutex<Receiver<Request>>, lookup: &Lookup) {
    loop {
        let next_request = {
            let Ok(guard) = receiver.lock() else {
                return;
            };
            guard.recv()
        };
        let Ok(request) = next_request else {
            return;
        };
        let outcome = if request.deadline <= Instant::now() {
            Err(Error::Expired)
        } else {
            lookup(&request.host, request.port)
                .and_then(|addresses| validate_addresses(addresses, request.port))
        };
        drop(request.reply.try_send(outcome));
    }
}

fn os_lookup(host: &str, port: u16) -> Result<Vec<SocketAddr>, Error> {
    let addresses = (host, port).to_socket_addrs().map_err(map_lookup_error)?;
    bound_addresses(addresses, port)
}

fn validate_addresses(addresses: Vec<SocketAddr>, port: u16) -> Result<Vec<SocketAddr>, Error> {
    bound_addresses(addresses, port)
}

fn bound_addresses(
    addresses: impl IntoIterator<Item = SocketAddr>,
    port: u16,
) -> Result<Vec<SocketAddr>, Error> {
    let mut bounded = Vec::with_capacity(MAX_RESOLVED_ADDRESSES);
    for address in addresses {
        if bounded.len() == MAX_RESOLVED_ADDRESSES {
            return Err(Error::TooManyAddresses);
        }
        if address.port() != port {
            return Err(Error::Lookup);
        }
        bounded.push(address);
    }
    if bounded.is_empty() {
        return Err(Error::Lookup);
    }
    Ok(bounded)
}

fn first_address(addresses: Vec<SocketAddr>) -> Result<SocketAddr, Error> {
    addresses.into_iter().next().ok_or(Error::Lookup)
}

fn is_onion_host(host: &str) -> bool {
    let normalized = host.trim_end_matches('.');
    normalized
        .rsplit_once('.')
        .is_some_and(|(_, suffix)| suffix.eq_ignore_ascii_case("onion"))
}

fn validate_host(host: &str, port: u16, deadline: Instant) -> Result<String, Error> {
    ensure_unexpired(deadline)?;
    if port == 0 || host.is_empty() || host.len() > MAX_QUERY_BYTES {
        return Err(Error::InvalidInput);
    }
    if host
        .chars()
        .any(|character| character.is_whitespace() || character.is_control())
    {
        return Err(Error::InvalidInput);
    }
    let host = if let Some(literal) = host
        .strip_prefix('[')
        .and_then(|value| value.strip_suffix(']'))
    {
        if literal.parse::<std::net::Ipv6Addr>().is_err() {
            return Err(Error::InvalidInput);
        }
        literal
    } else {
        host
    };
    if host.parse::<IpAddr>().is_err() && host.contains(':') {
        return Err(Error::InvalidInput);
    }
    if is_onion_host(host) {
        return Err(Error::OnionAddressBlocked);
    }
    Ok(host.to_owned())
}

fn ensure_unexpired(deadline: Instant) -> Result<(), Error> {
    if Instant::now() >= deadline {
        Err(Error::Expired)
    } else {
        Ok(())
    }
}

fn map_lookup_error(_: io::Error) -> Error {
    Error::Lookup
}

