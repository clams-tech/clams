#![doc = r" HTTP server loop, shared state and request limits."]
use std::{
    convert::Infallible,
    net::{IpAddr, SocketAddr},
    sync::{Arc, Mutex, PoisonError, RwLock},
    time::Duration,
};

use bytes::Bytes;
use http_body_util::Full;
use hyper::{
    HeaderMap, Method, Request, Response,
    body::Incoming,
    header::{HeaderName, HeaderValue},
    http::request::Parts,
    server::conn::http1,
    service::service_fn,
};
use hyper_util::rt::{TokioIo, TokioTimer};
use tokio::{
    net::{TcpListener, TcpStream},
    sync::{OwnedSemaphorePermit, Semaphore},
};

use crate::{
    config::Limits,
    limiter::{Admission, ClientKey, RateLimiter},
    log::ErrorLog,
    reply::Reply,
    routes,
    snapshot::Snapshot,
    startup::StartupError,
};

const HEADER_READ_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_REQUEST_BYTES: usize = 16 * 1024;
const ACCEPT_ERROR_PAUSE: Duration = Duration::from_millis(100);

#[doc = "A monotonic millisecond clock, injected so tests control time."]
pub(crate) type Clock = Arc<dyn Fn() -> u64 + Send + Sync>;

#[doc = "Everything request handling shares: the published snapshot, the limiter, and the bounds."]
pub(crate) struct AppState {
    snapshot: RwLock<Option<Arc<Snapshot>>>,
    limiter: Mutex<RateLimiter>,
    clock: Clock,
    client_ip_header: Option<HeaderName>,
    connections: Arc<Semaphore>,
    lifetime: Duration,
    log: ErrorLog,
}

impl AppState {
    #[doc = "State with no snapshot yet, so every request is answered `503` until one is published."]
    pub(crate) fn new(limits: &Limits, client_ip_header: Option<HeaderName>, clock: Clock) -> Self {
        Self {
            snapshot: RwLock::new(None),
            limiter: Mutex::new(RateLimiter::new(
                limits.burst,
                limits.per_minute,
                limits.tracked_clients,
            )),
            clock,
            client_ip_header,
            connections: Arc::new(Semaphore::new(limits.connections.get())),
            lifetime: limits.connection_lifetime,
            log: ErrorLog::new(),
        }
    }

    #[doc = "Make a snapshot visible to subsequent requests."]
    pub(crate) fn publish(&self, snapshot: Snapshot) {
        *self
            .snapshot
            .write()
            .unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(snapshot));
    }

    #[doc = "The snapshot currently being served."]
    pub(crate) fn snapshot(&self) -> Option<Arc<Snapshot>> {
        self.snapshot
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    #[doc = "Decide one request: charge the client's bucket, then route."]
    pub(crate) fn respond(&self, peer: IpAddr, parts: &Parts) -> Reply {
        let client = ClientKey::new(self.client_address(peer, &parts.headers));
        let cost = routes::cost(parts.uri.path());
        let admission = self
            .limiter
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .admit(client, cost, (self.clock)());
        if let Admission::Limited { retry_after_secs } = admission {
            let reply = Reply::limited(retry_after_secs);
            return if parts.method == Method::HEAD {
                reply.without_body()
            } else {
                reply
            };
        }
        let snapshot = self.snapshot();
        match routes::route(snapshot.as_deref(), parts) {
            Ok(reply) => reply,
            Err(error) => {
                self.log.report("request failed", &error);
                let reply = error.reply();
                if parts.method == Method::HEAD {
                    reply.without_body()
                } else {
                    reply
                }
            }
        }
    }

    fn client_address(&self, peer: IpAddr, headers: &HeaderMap) -> IpAddr {
        self.client_ip_header
            .as_ref()
            .and_then(|name| headers.get(name))
            .map_or(peer, |value| forwarded(value, peer))
    }
}

fn forwarded(value: &HeaderValue, peer: IpAddr) -> IpAddr {
    let Ok(text) = std::str::from_utf8(value.as_bytes()) else {
        return peer;
    };
    let Some(first) = text.split(',').map(str::trim).find(|part| !part.is_empty()) else {
        return peer;
    };
    parse_forwarded_ip(first).unwrap_or(peer)
}

fn parse_forwarded_ip(candidate: &str) -> Option<IpAddr> {
    if let Ok(ip) = candidate.parse::<IpAddr>() {
        return Some(ip);
    }
    if let Ok(socket) = candidate.parse::<SocketAddr>() {
        return Some(socket.ip());
    }
    let inner = candidate.strip_prefix('[')?.strip_suffix(']')?;
    let Ok(ip) = inner.parse::<IpAddr>() else {
        return None;
    };
    Some(ip)
}

#[doc = "Accept connections until the task is aborted, never holding more than the configured number."]
pub(crate) async fn serve(listener: TcpListener, state: Arc<AppState>) -> Result<(), StartupError> {
    loop {
        let permit = Arc::clone(&state.connections).acquire_owned().await?;
        match listener.accept().await {
            Ok((stream, peer)) => {
                spawn_connection(Arc::clone(&state), permit, stream, peer.ip());
            }
            Err(error) => {
                state.log.report("accepting a connection failed", &error);
                tokio::time::sleep(ACCEPT_ERROR_PAUSE).await;
            }
        }
    }
}

fn spawn_connection(
    state: Arc<AppState>,
    permit: OwnedSemaphorePermit,
    stream: TcpStream,
    peer: IpAddr,
) {
    tokio::spawn(async move {
        let lifetime = state.lifetime;
        let service = service_fn(move |request| {
            let state = Arc::clone(&state);
            async move { Ok::<_, Infallible>(handle(&state, peer, request)) }
        });
        let connection = http1::Builder::new()
            .timer(TokioTimer::new())
            .header_read_timeout(HEADER_READ_TIMEOUT)
            .max_buf_size(MAX_REQUEST_BYTES)
            .serve_connection(TokioIo::new(stream), service);
        let outcome = tokio::time::timeout(lifetime, connection).await;
        drop(outcome);
        drop(permit);
    });
}

fn handle(state: &AppState, peer: IpAddr, request: Request<Incoming>) -> Response<Full<Bytes>> {
    let (parts, body) = request.into_parts();
    drop(body);
    state.respond(peer, &parts).into_response()
}
