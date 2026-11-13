#![doc = r" HTTP server loop, shared state and request limits."]
use std::{
    convert::Infallible,
    io,
    net::IpAddr,
    sync::{Arc, Mutex, PoisonError, RwLock},
    time::Duration,
};

use bytes::Bytes;
use http_body_util::Full;
use hyper::{
    HeaderMap, Request, Response,
    body::Incoming,
    header::{HeaderName, HeaderValue},
    http::request::Parts,
    server::conn::http1,
    service::service_fn,
};
use hyper_util::rt::{TokioIo, TokioTimer};
use tokio::{
    net::{TcpListener, TcpStream},
    sync::{
        OwnedSemaphorePermit, Semaphore,
        mpsc::{self, error::TrySendError},
    },
};

use crate::{
    config::Limits,
    limiter::{Admission, ClientKey, RateLimiter},
    log::report,
    reply::Reply,
    routes,
    snapshot::Snapshot,
    startup::StartupError,
};

const HEADER_READ_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_REQUEST_BYTES: usize = 16 * 1024;
const FATAL_CHANNEL: usize = 1;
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
    pub(crate) fn respond(&self, peer: IpAddr, parts: &Parts) -> (Reply, io::Result<()>) {
        let client = ClientKey::new(self.client_address(peer, &parts.headers));
        let cost = routes::cost(parts.uri.path());
        let admission = self
            .limiter
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .admit(client, cost, (self.clock)());
        if let Admission::Limited { retry_after_secs } = admission {
            return (Reply::limited(retry_after_secs), Ok(()));
        }
        let snapshot = self.snapshot();
        match routes::route(snapshot.as_deref(), parts) {
            Ok(reply) => (reply, Ok(())),
            Err(error) => (error.reply(), report("request failed", &error)),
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
    std::str::from_utf8(value.as_bytes())
        .map(str::trim)
        .map_or(peer, |text| text.parse().unwrap_or(peer))
}

#[doc = "Accept connections until the task is aborted, never holding more than the configured number."]
#[doc = "Stops with `LogUnavailable` once standard error can no longer be written."]
pub(crate) async fn serve(listener: TcpListener, state: Arc<AppState>) -> Result<(), StartupError> {
    let (fatal, mut unlogged) = mpsc::channel(FATAL_CHANNEL);
    loop {
        let permit = or_fatal(
            &mut unlogged,
            Arc::clone(&state.connections).acquire_owned(),
        )
        .await??;
        match or_fatal(&mut unlogged, listener.accept()).await? {
            Ok((stream, peer)) => {
                spawn_connection(Arc::clone(&state), permit, stream, peer.ip(), fatal.clone());
            }
            Err(error) => {
                report("accepting a connection failed", &error)
                    .map_err(StartupError::LogUnavailable)?;
                tokio::time::sleep(ACCEPT_ERROR_PAUSE).await;
            }
        }
    }
}

async fn or_fatal<T>(
    unlogged: &mut mpsc::Receiver<io::Error>,
    work: impl Future<Output = T>,
) -> Result<T, StartupError> {
    tokio::select! {
        output = work => Ok(output),
        Some(error) = unlogged.recv() => Err(StartupError::LogUnavailable(error)),
    }
}

fn note_unlogged(fatal: &mpsc::Sender<io::Error>, logged: io::Result<()>) {
    if let Err(error) = logged {
        match fatal.try_send(error) {
            Ok(()) | Err(TrySendError::Full(_) | TrySendError::Closed(_)) => {}
        }
    }
}

fn spawn_connection(
    state: Arc<AppState>,
    permit: OwnedSemaphorePermit,
    stream: TcpStream,
    peer: IpAddr,
    fatal: mpsc::Sender<io::Error>,
) {
    tokio::spawn(async move {
        let lifetime = state.lifetime;
        let service = service_fn(move |request| {
            let state = Arc::clone(&state);
            let fatal = fatal.clone();
            async move {
                let (response, logged) = handle(&state, peer, request);
                note_unlogged(&fatal, logged);
                Ok::<_, Infallible>(response)
            }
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

fn handle(
    state: &AppState,
    peer: IpAddr,
    request: Request<Incoming>,
) -> (Response<Full<Bytes>>, io::Result<()>) {
    let (parts, body) = request.into_parts();
    drop(body);
    let (reply, logged) = state.respond(peer, &parts);
    (reply.into_response(), logged)
}
