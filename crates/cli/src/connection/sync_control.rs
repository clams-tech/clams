#![doc = r" Sync control: progress and sync output."]

use clams_engine::connections::{ConnectionSyncError, SyncStop};
use clams_ledger::ConnectionId;
use serde_json::{Value, json};

use crate::storage::{CliResult, Output, record_output};

mod progress;

pub(super) use progress::SyncProgress;

#[doc = r" The human next step after a sync that reached a provider, since reports read journals"]
#[doc = r" built by `journals process`, not the archive."]
pub(super) const JOURNALS_NEXT: &str =
    "Next: run clams-cli journals process to update journals before reading reports.";

#[doc = r" Values supplied by the owning sync driver to render one invocation's outcome."]
pub(super) struct SyncOutput {
    pub message: String,
    pub connection: ConnectionId,
    pub data_revision: Option<u64>,
    pub progress: SyncProgress,
    pub status: Option<Value>,
    pub stop: Option<SyncStop>,
}

#[doc = r" Renders what one sync did: its progress, the family status and the actual stop reason."]
pub(super) fn sync_output(request: SyncOutput) -> CliResult<Output> {
    let SyncOutput {
        message,
        connection,
        data_revision,
        progress,
        status,
        stop,
    } = request;
    let message = if progress == SyncProgress::StoppedBeforeStart {
        message
    } else {
        format!("{message}\n{JOURNALS_NEXT}")
    };
    let mut value = json!({
        "schema": "clams.connection-sync-kind.v1",
        "connection_id": connection.to_string(),
        "progress": progress.as_str(),
        "sync_stop": stop.map(SyncStop::as_str),
        "status": status.unwrap_or(Value::Null),
    });
    let object = value.as_object_mut().ok_or(ConnectionSyncError::Internal)?;
    if let Some(data_revision) = data_revision {
        object.insert("data_revision".into(), Value::from(data_revision));
    }
    let mut result = record_output(message, value)?;
    if stop == Some(SyncStop::Cancelled) {
        result.exit_code = 130;
    }
    result.diagnostic_outcome = progress.diagnostic_outcome(stop);
    Ok(result)
}
