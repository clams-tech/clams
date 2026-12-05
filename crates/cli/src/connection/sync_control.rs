#![doc = r" Sync control: progress and sync output."]

use clams_engine::connections::{ConnectionSyncDisposition, ConnectionSyncRow, SyncStop};

use crate::storage::{CliResult, Output, record_output};

mod progress;

pub(super) use progress::SyncProgress;

#[doc = r" The human next step after a sync that reached a provider, since reports read journals"]
#[doc = r" built by `journals process`, not the archive."]
pub(super) const JOURNALS_NEXT: &str =
    "Next: run clams journals process to update journals before reading reports.";

#[doc = r" Values supplied by the owning sync driver to render one invocation's outcome."]
pub(super) struct SyncOutput<'row> {
    pub message: String,
    pub row: &'row ConnectionSyncRow,
    pub label: Option<&'row str>,
    pub disposition: ConnectionSyncDisposition,
    pub progress: SyncProgress,
    pub stop: Option<SyncStop>,
}

#[doc = r" Renders what one sync did using the unified `clams.connection-sync.v1` JSON schema."]
pub(super) fn sync_output(request: SyncOutput<'_>) -> CliResult<Output> {
    let SyncOutput {
        message,
        row,
        label,
        disposition,
        progress,
        stop,
    } = request;
    let next =
        super::sync::render::next_command(std::slice::from_ref(row), Some(row.connection_id), stop);
    let message = match next.as_deref() {
        Some(command) if command.starts_with("clams connection sync") => {
            format!("{message}\nNext: run {command} to resume.")
        }
        Some("clams journals process") if progress != SyncProgress::StoppedBeforeStart => {
            format!("{message}\n{JOURNALS_NEXT}")
        }
        Some(command) if progress != SyncProgress::StoppedBeforeStart => {
            format!("{message}\nNext: {command}")
        }
        Some(_) | None => message,
    };
    let mut connection_labels = std::collections::BTreeMap::new();
    if let Some(label) = label {
        connection_labels.insert(row.connection_id, label.to_owned());
    }
    let value = super::sync::render::summary_json(
        1,
        disposition,
        std::slice::from_ref(row),
        &connection_labels,
        stop,
        next.as_deref(),
    )?;
    let mut result = record_output(message, value)?;
    if stop == Some(SyncStop::Cancelled) {
        result.exit_code = 130;
    }
    result.outcome = progress.outcome(stop);
    Ok(result)
}
