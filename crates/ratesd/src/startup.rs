#![doc = r" Daemon startup errors and the stop channel."]
use std::sync::Arc;

use tokio::{net::TcpListener, sync::mpsc};

use crate::{
    clock::{self, ClockError},
    config::{Config, ConfigError},
    refresh::{Endpoints, RefreshError, Refresher},
    server::{self, AppState},
    service, shutdown,
    store::Store,
    upstream::{Fetcher, UpstreamError},
};

const MAX_UPSTREAM_BYTES: usize = 8 * 1024 * 1024;
const STOP_CHANNEL: usize = 4;

#[doc = "Why the server stopped or could not start."]
#[derive(Debug, thiserror::Error)]
pub(crate) enum StartupError {
    #[doc = "The configuration was invalid."]
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[doc = "The async runtime could not start."]
    #[error("starting the async runtime failed")]
    Runtime(#[source] std::io::Error),
    #[doc = "The listener could not bind."]
    #[error("binding the listener failed")]
    Bind(#[source] std::io::Error),
    #[doc = "A signal handler could not be installed or failed."]
    #[error("signal handling failed")]
    Signal(#[source] std::io::Error),
    #[doc = "The upstream HTTP client could not be built."]
    #[error(transparent)]
    Upstream(#[from] UpstreamError),
    #[doc = "Stored data could not be loaded."]
    #[error(transparent)]
    Load(#[from] RefreshError),
    #[doc = "The connection limiter closed."]
    #[error("the connection limiter closed")]
    Limiter(#[from] tokio::sync::AcquireError),
    #[doc = "The system clock failed."]
    #[error(transparent)]
    Clock(#[from] ClockError),
    #[doc = "Standard error could not be written, so the daemon would run unobserved."]
    #[error("writing the log failed")]
    LogUnavailable(#[source] std::io::Error),
    #[doc = "Every stop channel closed without a reason."]
    #[error("server tasks ended unexpectedly")]
    Tasks,
}

#[doc = "Where a task reports why the process should stop."]
pub(crate) type Stop = mpsc::Sender<Result<(), StartupError>>;

#[doc = "Bind, load stored data, and run the listener and the refresher until a signal or failure."]
pub(crate) async fn serve(config: Config) -> Result<(), StartupError> {
    let listener = TcpListener::bind(config.listen)
        .await
        .map_err(StartupError::Bind)?;
    let state = Arc::new(AppState::new(
        &config.limits,
        config.client_ip_header.clone(),
        clock::monotonic(),
    ));
    let refresher = Refresher::load(
        Store::new(config.data_dir.clone()),
        Fetcher::new(MAX_UPSTREAM_BYTES)?,
        Endpoints::default(),
        config.fred_api_key.clone(),
    )
    .await?;
    let (stop, mut stopped) = mpsc::channel(STOP_CHANNEL);
    let mut tasks = shutdown::spawn_signal_tasks(&stop)?;
    let server_stop = stop.clone();
    let server_state = Arc::clone(&state);
    tasks.push(tokio::spawn(async move {
        let result = server::serve(listener, server_state).await;
        server_stop.send(result).await
    }));
    tasks.push(tokio::spawn(async move {
        let error = service::run(state, refresher, config.refresh_interval).await;
        stop.send(Err(error)).await
    }));
    let reason = stopped.recv().await.unwrap_or(Err(StartupError::Tasks));
    for task in tasks {
        task.abort();
    }
    reason
}
