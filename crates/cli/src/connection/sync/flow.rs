#![doc = "Renders one family sync's archive outcome, or the output for a sync that stopped before any work ran."]

use clams_engine::connections::{ConnectionSyncRow, SyncStop};
use clams_ledger::ConnectionId;

use super::{FamilySyncResult, archive::archive_output, render::started_failure_output};
use crate::{
    connection::sync_control::{SyncOutput, SyncProgress, sync_output},
    storage::{CliResult, Output},
};

#[doc = r" Render one family sync: the archive outcome, or the stop that ended it first."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns an error for a failed sync or an output that cannot be rendered."]
pub(super) fn render_family(label: &str, result: &FamilySyncResult<'_>) -> CliResult<Output> {
    let connection_id = result.row.connection_id;
    let rendered = match archive_output(connection_id, label, result) {
        Ok(Some(output)) => Ok(output),
        Ok(None) => stopped_output(connection_id, label, result),
        Err(error) => Err(error),
    };
    started_failure_output(result, rendered)
}

fn stopped_output(
    connection_id: ConnectionId,
    label: &str,
    result: &FamilySyncResult<'_>,
) -> CliResult<Output> {
    let row: &ConnectionSyncRow = &result.row;
    super::facade::check_family_row(row)?;
    let (progress, message) = match row.stop {
        Some(SyncStop::Cancelled) => (
            SyncProgress::Cancelled,
            format!("Sync cancelled for {label} connection {connection_id} before any work ran"),
        ),
        Some(stop) => (
            SyncProgress::StoppedBeforeStart,
            format!(
                "Sync of {label} connection {connection_id} stopped by {} before any work ran",
                stop.as_str()
            ),
        ),
        None => (
            SyncProgress::Limited,
            format!("Sync of {label} connection {connection_id} ran no work"),
        ),
    };
    sync_output(SyncOutput {
        message,
        row,
        label: result.connection_label.as_deref(),
        disposition: result.disposition,
        progress,
        stop: row.stop,
    })
}
