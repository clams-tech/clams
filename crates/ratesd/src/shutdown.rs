#![doc = r" Signal handlers that request daemon shutdown."]
#[cfg(unix)]
use tokio::signal::unix::{SignalKind, signal};
#[cfg(windows)]
use tokio::signal::windows::ctrl_break;
use tokio::task::JoinHandle;

use crate::startup::{StartupError, Stop};

type Task = JoinHandle<Result<(), tokio::sync::mpsc::error::SendError<Result<(), StartupError>>>>;

#[doc = "Start tasks that ask the process to stop on Ctrl-C or platform termination signal."]
pub(crate) fn spawn_signal_tasks(stop: &Stop) -> Result<Vec<Task>, StartupError> {
    let interrupt_stop = stop.clone();
    let interrupt = tokio::spawn(async move {
        let outcome = tokio::signal::ctrl_c().await.map_err(StartupError::Signal);
        interrupt_stop.send(outcome).await
    });
    spawn_with_terminate(stop, interrupt)
}

#[cfg(unix)]
fn spawn_with_terminate(stop: &Stop, interrupt: Task) -> Result<Vec<Task>, StartupError> {
    let mut terminate = signal(SignalKind::terminate()).map_err(StartupError::Signal)?;
    let terminate_stop = stop.clone();
    let terminate_task = tokio::spawn(async move {
        terminate.recv().await;
        terminate_stop.send(Ok(())).await
    });
    Ok(vec![interrupt, terminate_task])
}

#[cfg(windows)]
fn spawn_with_terminate(stop: &Stop, interrupt: Task) -> Result<Vec<Task>, StartupError> {
    let mut terminate = ctrl_break().map_err(StartupError::Signal)?;
    let terminate_stop = stop.clone();
    let terminate_task = tokio::spawn(async move {
        terminate.recv().await;
        terminate_stop.send(Ok(())).await
    });
    Ok(vec![interrupt, terminate_task])
}
