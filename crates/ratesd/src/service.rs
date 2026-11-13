#![doc = r" Daemon run loop that publishes snapshots and serves requests until shutdown."]
use std::{sync::Arc, time::Duration};

use crate::{
    clock::{day_start, wall_hour},
    log::report,
    refresh::Refresher,
    server::AppState,
    snapshot::{Snapshot, SnapshotError},
    startup::StartupError,
};

#[doc = "Why snapshot publication failed."]
#[derive(Debug, thiserror::Error)]
pub(crate) enum PublishError {
    #[doc = "The sources could not be turned into a snapshot."]
    #[error(transparent)]
    Snapshot(#[from] SnapshotError),
    #[doc = "The blocking build task failed."]
    #[error("snapshot build task failed")]
    Join(#[from] tokio::task::JoinError),
    #[doc = "The cutoff hour was invalid."]
    #[error(transparent)]
    Cutoff(#[from] clams_rates::ModelError),
}

#[doc = "Keep the served snapshot current until the system clock or the log fails."]
#[doc = ""]
#[doc = "Each pass refreshes the sources and publishes a snapshot. Nothing is published until every"]
#[doc = "Bitstamp market has caught up once, so clients never download an archive with a hole in its"]
#[doc = "history. Passes repeat immediately while a backfill has pages left and otherwise wait for"]
#[doc = "`interval`. Source failures are reported and retried on the next pass."]
pub(crate) async fn run(
    state: Arc<AppState>,
    mut refresher: Refresher,
    interval: Duration,
) -> StartupError {
    match pass_loop(&state, &mut refresher, interval).await {
        Ok(never) => match never {},
        Err(error) => error,
    }
}

async fn pass_loop(
    state: &AppState,
    refresher: &mut Refresher,
    interval: Duration,
) -> Result<std::convert::Infallible, StartupError> {
    loop {
        let now = wall_hour()?;
        let outcome = refresher.refresh(now).await;
        for error in &outcome.errors {
            report("refresh failed", error).map_err(StartupError::LogUnavailable)?;
        }
        let publishable = outcome.caught_up || state.snapshot().is_some();
        if publishable && let Err(error) = publish(state, refresher, now).await {
            report("publishing rates failed", &error).map_err(StartupError::LogUnavailable)?;
        }
        if outcome.caught_up || !outcome.errors.is_empty() {
            tokio::time::sleep(interval).await;
        }
    }
}

async fn publish(
    state: &AppState,
    refresher: &Refresher,
    now: clams_rates::UtcHour,
) -> Result<(), PublishError> {
    let cutoff = day_start(now)?;
    let sources = refresher.sources().clone();
    let previous = state.snapshot();
    let snapshot = tokio::task::spawn_blocking(move || {
        previous
            .as_deref()
            .and_then(|previous| previous.advance(&sources, cutoff))
            .unwrap_or_else(|| Snapshot::build(sources, cutoff))
    })
    .await??;
    state.publish(snapshot);
    Ok(())
}
