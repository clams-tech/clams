#![doc = r" Daemon run loop that publishes snapshots and serves requests until shutdown."]
use std::{io::Write, sync::Arc, time::Duration};

use crate::{
    clock::{day_start, wall_hour},
    log::ErrorLog,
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

#[doc = "Keep the served snapshot current until the system clock fails."]
#[doc = ""]
#[doc = "Each pass refreshes the sources and publishes a snapshot. Nothing is published until every"]
#[doc = "Bitstamp market has caught up once, so clients never download an archive with a hole in its"]
#[doc = "history. Passes repeat immediately while a backfill has pages left and otherwise wait for"]
#[doc = "`interval`. Source failures and log write errors never stop the daemon."]
pub(crate) async fn run(
    state: Arc<AppState>,
    mut refresher: Refresher,
    interval: Duration,
) -> StartupError {
    let log = ErrorLog::new();
    match pass_loop(&state, &mut refresher, &log, interval).await {
        Ok(never) => match never {},
        Err(error) => error,
    }
}

async fn pass_loop(
    state: &AppState,
    refresher: &mut Refresher,
    log: &ErrorLog,
    interval: Duration,
) -> Result<std::convert::Infallible, StartupError> {
    loop {
        let now = wall_hour()?;
        let should_sleep = run_pass(state, refresher, log, None, now).await;
        if should_sleep {
            tokio::time::sleep(next_wake(interval)).await;
        }
    }
}

fn next_wake(interval: Duration) -> Duration {
    const HOUR_SECS: u64 = 3_600;
    const BOUNDARY_BUFFER_SECS: u64 = 15;
    let Ok(elapsed) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) else {
        return interval;
    };
    let into_hour = elapsed.as_secs().checked_rem(HOUR_SECS).unwrap_or(0);
    let until_boundary = HOUR_SECS
        .saturating_sub(into_hour)
        .saturating_add(BOUNDARY_BUFFER_SECS);
    interval.min(Duration::from_secs(until_boundary))
}

pub(crate) async fn run_pass(
    state: &AppState,
    refresher: &mut Refresher,
    log: &ErrorLog,
    mut writer: Option<&mut (dyn Write + Send)>,
    now: clams_rates::UtcHour,
) -> bool {
    let outcome = refresher.refresh(now).await;
    for error in &outcome.errors {
        match writer.as_deref_mut() {
            Some(sink) => log.report_to(sink, "refresh failed", error),
            None => log.report("refresh failed", error),
        }
    }
    let publishable = outcome.caught_up || state.snapshot().is_some();
    if publishable && let Err(error) = publish(state, refresher, now).await {
        match writer {
            Some(sink) => log.report_to(sink, "publishing rates failed", &error),
            None => log.report("publishing rates failed", &error),
        }
    }
    outcome.caught_up || !outcome.errors.is_empty()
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
