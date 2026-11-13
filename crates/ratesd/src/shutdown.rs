#![doc = r" Signal handlers that request daemon shutdown."]
use tokio::{
    signal::unix::{SignalKind, signal},
    task::JoinHandle,
};

use crate::startup::{StartupError, Stop};

type Task = JoinHandle<Result<(), tokio::sync::mpsc::error::SendError<Result<(), StartupError>>>>;

#[doc = "Start tasks that ask the process to stop on Ctrl-C or SIGTERM."]
pub(crate) fn spawn_signal_tasks(stop: &Stop) -> Result<Vec<Task>, StartupError> {
    let mut terminate = signal(SignalKind::terminate()).map_err(StartupError::Signal)?;
    let interrupt_stop = stop.clone();
    let terminate_stop = stop.clone();
    Ok(vec![
        tokio::spawn(async move {
            let outcome = tokio::signal::ctrl_c().await.map_err(StartupError::Signal);
            interrupt_stop.send(outcome).await
        }),
        tokio::spawn(async move {
            terminate.recv().await;
            terminate_stop.send(Ok(())).await
        }),
    ])
}
