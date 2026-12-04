#![doc = r" Bounded, read-only Electrum JSON-RPC fetch."]
#![doc = r""]
#![doc = r" Call this blocking API from a synchronous thread, never an async executor."]

use std::{
    collections::BTreeMap,
    fmt,
    sync::{Arc, Mutex, MutexGuard, TryLockError},
    time::{Duration, Instant},
};

use clams_source::electrum::{ElectrumEndpoint, Request, response_id};
use rustls::ClientConfig;

mod error;
#[cfg(feature = "liquid")]
mod liquid;
#[doc = "TLS trust and enrollment for onchain endpoints."]
pub mod tls;
mod transport;
pub use error::Error;

pub use clams_source::electrum::ElectrumEndpoint as Endpoint;
#[cfg(feature = "liquid")]
pub use liquid::LiquidResponse;

#[doc = r" Maximum JSON-RPC requests in one pipelined `fetch_many` call."]
pub const MAX_BATCH_REQUESTS: usize = 256;

#[doc = r" JSON-RPC id of the first request on the wire; a batch uses consecutive ids."]
const FIRST_REQUEST_ID: u64 = 1;

#[doc = r" Finite per-request time and response-body bounds."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Limits {
    pub(crate) timeout: Duration,
    pub(crate) max_response_bytes: usize,
}

impl Limits {
    #[doc = r" Set the total request timeout and maximum retained body length."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects zero limits and a body limit that cannot support one overflow byte."]
    pub const fn new(timeout: Duration, max_response_bytes: usize) -> Result<Self, Error> {
        if timeout.is_zero() || max_response_bytes == 0 || max_response_bytes == usize::MAX {
            return Err(Error::InvalidLimits);
        }
        Ok(Self {
            timeout,
            max_response_bytes,
        })
    }
}

#[doc = r" Exact JSON-RPC response evidence. Bodies and request identifiers are redacted in Debug."]
#[non_exhaustive]
#[derive(Clone, Eq, PartialEq)]
pub struct Response {
    #[doc = r" Request whose JSON-RPC method was sent."]
    pub request: Request,
    #[doc = r" Exact bounded response body, including malformed protocol payloads."]
    pub body: Vec<u8>,
}

impl Response {
    #[doc = r" Construct an Electrum response from its request and raw body."]
    #[must_use]
    pub const fn new(request: Request, body: Vec<u8>) -> Self {
        Self { request, body }
    }
}

impl fmt::Debug for Response {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Response")
            .field("body_bytes", &self.body.len())
            .finish_non_exhaustive()
    }
}

#[doc = r" Reusable blocking client with no retries. One TCP or TLS session is reused"]
#[doc = r" across `fetch` calls until a transport error forces a reconnect."]
pub struct Client {
    endpoint: ElectrumEndpoint,
    limits: Limits,
    tls: Option<Arc<ClientConfig>>,
    connection: Mutex<Option<transport::Connection>>,
    proxy: Option<clams_source::proxy::TorProxy>,
}

impl fmt::Debug for Client {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Client")
            .field("limits", &self.limits)
            .finish_non_exhaustive()
    }
}

impl Client {
    #[doc = r" Initialize transport for one explicitly configured endpoint."]
    #[must_use]
    pub fn new(endpoint: ElectrumEndpoint, limits: Limits) -> Self {
        let tls = endpoint
            .as_str()
            .starts_with("ssl://")
            .then(tls::public_roots);
        Self {
            endpoint,
            limits,
            tls,
            connection: Mutex::new(None),
            proxy: None,
        }
    }

    #[doc = "Uses the selected TLS configuration for this encrypted endpoint."]
    #[must_use]
    pub fn with_tls(mut self, config: ClientConfig) -> Self {
        self.tls = Some(Arc::new(config));
        self
    }

    #[doc = "Routes onion TCP and DNS through SOCKS5 before TLS; clearnet targets connect directly."]
    #[must_use]
    pub fn with_proxy(mut self, proxy: Option<&clams_source::proxy::TorProxy>) -> Self {
        self.proxy = proxy.cloned();
        self.connection = Mutex::new(None);
        self
    }

    #[doc = r" Fetch one read-only JSON-RPC request without interpreting its payload."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns a redacted busy, transport, timeout, or response-size failure."]
    pub fn fetch(&self, request: &Request) -> Result<Response, Error> {
        self.fetch_with_deadline(request, None)
    }

    #[doc = r" Fetch one request before both the configured timeout and `deadline`."]
    #[doc = r""]
    #[doc = r" The supplied instant is an absolute monotonic deadline. Preparation,"]
    #[doc = r" connection setup, TLS I/O, and response framing share the earlier of it"]
    #[doc = r" and the client's configured timeout."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns a redacted busy, transport, timeout, or response-size failure."]
    pub fn fetch_until(&self, request: &Request, deadline: Instant) -> Result<Response, Error> {
        self.fetch_with_deadline(request, Some(deadline))
    }

    #[doc = r" Fetch one native Liquid request before both the configured timeout and `deadline`."]
    #[doc = ""]
    #[doc = r" The returned body is the exact bounded response frame, before Source"]
    #[doc = r" decoding. `request_id` is the id sent on the wire; the body may contain"]
    #[doc = r" malformed or mismatched response data for the caller to reject."]
    #[doc = ""]
    #[doc = r" # Errors"]
    #[doc = r" Returns a redacted busy, transport, timeout, or response-size failure."]
    #[cfg(feature = "liquid")]
    pub fn fetch_liquid_until(
        &self,
        request: &clams_source::liquid_electrum::Request,
        deadline: Instant,
    ) -> Result<LiquidResponse, Error> {
        let deadline = operation_deadline(self.limits.timeout, Some(deadline))?;
        let request_id = FIRST_REQUEST_ID;
        let payload = request.rpc_line_with_id(request_id).into_bytes();
        self.round_trip_many_at(
            std::slice::from_ref(&payload),
            deadline,
            transport::FramePolicy::Liquid {
                expected_id: request_id,
            },
            |bodies| {
                Ok(LiquidResponse {
                    request: request.clone(),
                    request_id,
                    body: one_body(bodies)?,
                })
            },
        )
    }

    fn fetch_with_deadline(
        &self,
        request: &Request,
        requested_deadline: Option<Instant>,
    ) -> Result<Response, Error> {
        let deadline = operation_deadline(self.limits.timeout, requested_deadline)?;
        let payload = request.rpc_line().into_bytes();
        self.round_trip_many_at(
            std::slice::from_ref(&payload),
            deadline,
            transport::FramePolicy::Bitcoin,
            |bodies| {
                Ok(Response {
                    request: request.clone(),
                    body: one_body(bodies)?,
                })
            },
        )
    }

    #[doc = r" Fetch one pipelined JSON-RPC batch without interpreting payloads."]
    #[doc = r""]
    #[doc = r" Requests are written in order with ids `1..=n`. Responses are matched by"]
    #[doc = r" JSON-RPC id so a reordering server still binds each body to its request."]
    #[doc = r" Notification lines (no id) are skipped. An empty slice returns no I/O."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns a redacted busy, transport, timeout, response-size, or batch-limit failure."]
    pub fn fetch_many(&self, requests: &[Request]) -> Result<Vec<Response>, Error> {
        self.fetch_many_with_deadline(requests, None)
    }

    #[doc = r" Fetch a batch before both the configured timeout and `deadline`."]
    #[doc = r""]
    #[doc = r" An empty batch remains a zero-I/O success, even when `deadline` has"]
    #[doc = r" elapsed. Nonempty batches share one effective deadline across encoding,"]
    #[doc = r" connection setup, writes, and response framing."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns a redacted busy, transport, timeout, response-size, or batch-limit failure."]
    pub fn fetch_many_until(
        &self,
        requests: &[Request],
        deadline: Instant,
    ) -> Result<Vec<Response>, Error> {
        self.fetch_many_with_deadline(requests, Some(deadline))
    }

    fn fetch_many_with_deadline(
        &self,
        requests: &[Request],
        requested_deadline: Option<Instant>,
    ) -> Result<Vec<Response>, Error> {
        if requests.len() > MAX_BATCH_REQUESTS {
            return Err(Error::InvalidLimits);
        }
        if requests.is_empty() {
            return Ok(Vec::new());
        }
        let deadline = operation_deadline(self.limits.timeout, requested_deadline)?;
        let payloads: Vec<Vec<u8>> = requests
            .iter()
            .zip(FIRST_REQUEST_ID..)
            .map(|(request, id)| request.rpc_line_with_id(id).into_bytes())
            .collect();
        self.round_trip_many_at(
            &payloads,
            deadline,
            transport::FramePolicy::Bitcoin,
            |bodies| assign_bodies(requests, bodies, self.limits.max_response_bytes),
        )
    }

    fn round_trip_many_at<T>(
        &self,
        payloads: &[Vec<u8>],
        deadline: Instant,
        frame_policy: transport::FramePolicy,
        build_response: impl FnOnce(Vec<Vec<u8>>) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let mut slot = self.lock_connection(deadline)?;
        if slot.is_none() {
            *slot = Some(transport::Connection::open(
                self.endpoint.as_str(),
                self.tls.as_ref(),
                self.proxy.as_ref(),
                deadline,
            )?);
        }
        let exchange = match slot.as_mut() {
            Some(connection) => {
                connection.round_trip_many(payloads, self.limits, deadline, frame_policy)
            }
            None => Err(Error::Transport),
        };
        finish_exchange(&mut slot, exchange, deadline, build_response)
    }

    fn lock_connection(
        &self,
        deadline: Instant,
    ) -> Result<MutexGuard<'_, Option<transport::Connection>>, Error> {
        ensure_unexpired(deadline)?;
        let slot = match self.connection.try_lock() {
            Ok(slot) => slot,
            Err(TryLockError::WouldBlock) => return Err(Error::Busy),
            Err(TryLockError::Poisoned(poisoned)) => {
                drop(poisoned);
                return Err(Error::Poisoned);
            }
        };
        ensure_unexpired(deadline)?;
        Ok(slot)
    }
}

fn finish_exchange<T>(
    slot: &mut Option<transport::Connection>,
    exchange: Result<transport::Exchange, Error>,
    deadline: Instant,
    build_response: impl FnOnce(Vec<Vec<u8>>) -> Result<T, Error>,
) -> Result<T, Error> {
    let outcome = match exchange {
        Ok(exchange) => {
            if !exchange.connection_reusable {
                *slot = None;
            }
            build_response(exchange.bodies).and_then(|response| {
                ensure_unexpired(deadline)?;
                Ok(response)
            })
        }
        Err(error) => Err(error),
    };
    match outcome {
        Ok(response) => Ok(response),
        Err(error) => {
            *slot = None;
            Err(error)
        }
    }
}

fn operation_deadline(timeout: Duration, requested: Option<Instant>) -> Result<Instant, Error> {
    let configured = Instant::now().checked_add(timeout).ok_or(Error::Timeout)?;
    let deadline = requested.map_or(configured, |deadline| deadline.min(configured));
    ensure_unexpired(deadline)?;
    Ok(deadline)
}

fn ensure_unexpired(deadline: Instant) -> Result<(), Error> {
    if Instant::now() >= deadline {
        Err(Error::Timeout)
    } else {
        Ok(())
    }
}

fn assign_bodies(
    requests: &[Request],
    bodies: Vec<Vec<u8>>,
    max_response_bytes: usize,
) -> Result<Vec<Response>, Error> {
    if bodies.len() != requests.len() {
        return Err(Error::Transport);
    }
    let mut pending: BTreeMap<u64, usize> = (FIRST_REQUEST_ID..).zip(0..requests.len()).collect();
    let mut assigned = vec![None; requests.len()];
    for body in bodies {
        let id = response_id(&body, max_response_bytes).ok_or(Error::Transport)?;
        let index = pending.remove(&id).ok_or(Error::Transport)?;
        let request = requests.get(index).ok_or(Error::Transport)?.clone();
        let slot = assigned.get_mut(index).ok_or(Error::Transport)?;
        if slot.is_some() {
            return Err(Error::Transport);
        }
        *slot = Some(Response { request, body });
    }
    assigned
        .into_iter()
        .map(|response| response.ok_or(Error::Transport))
        .collect()
}

fn one_body(mut bodies: Vec<Vec<u8>>) -> Result<Vec<u8>, Error> {
    if bodies.len() != 1 {
        return Err(Error::Transport);
    }
    Ok(bodies.remove(0))
}

