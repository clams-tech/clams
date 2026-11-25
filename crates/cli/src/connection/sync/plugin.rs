#![doc = r" Sync output of a plugin connection: what the plugin committed, or its redacted failure naming the plugin."]

use clams_engine::connections::{
    ConnectionSyncError, ConnectionSyncFamilyDetail, PluginSyncStats, SyncStop,
};
use serde_json::{Value, json};

use super::{
    FamilySyncResult,
    family::{StartedOutput, effective_stop, mismatched_detail, started_output},
};
use crate::{
    connection::sync_control::SyncProgress,
    storage::{CliResult, Output},
};

fn status(plugin: &str, stats: &PluginSyncStats) -> Value {
    json!({
        "plugin": plugin,
        "pages": stats.pages,
        "records": stats.records,
        "remapped": stats.remapped,
        "full_resync": stats.full_resync,
        "completed": stats.completed,
    })
}

#[doc = r" Render one plugin connection's sync."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns the plugin's failure, naming the plugin and without the connection's credential, or"]
#[doc = r" the row's own failure when the sync stopped before reaching the plugin. A connection that is"]
#[doc = r" not authorized yet renders the failed body with `authorization_required` and says how to"]
#[doc = r" authorize it."]
pub(super) fn render(result: &FamilySyncResult<'_>) -> CliResult<Output> {
    let row = &result.row;
    let Some(ConnectionSyncFamilyDetail::Plugin {
        plugin,
        stats,
        failure,
    }) = row.family_detail.as_ref()
    else {
        return Err(mismatched_detail(row));
    };
    if let Some(error) = row.error_code {
        let reason = failure.clone().unwrap_or_else(|| error.to_string());
        if error == ConnectionSyncError::AuthorizationRequired {
            let cancelled = result.execution.cancellation_token().is_cancelled();
            let mut output = super::render::engine_error(error, cancelled)?;
            output.failure = Some(reason.into());
            return Ok(output);
        }
        if stats.pages == 0 {
            return Err(reason.into());
        }
        return Err(format!(
            "{reason}; {} committed page(s) are retained and the next sync resumes from the stored cursor",
            stats.pages
        )
        .into());
    }
    let stop = effective_stop(row, false);
    let summary = format!(
        "{} page(s), {} record(s), {} re-mapped",
        stats.pages, stats.records, stats.remapped
    );
    let (progress, message) = match stop {
        Some(SyncStop::Cancelled) => (
            SyncProgress::Cancelled,
            format!("Plugin {plugin} sync cancelled after {summary}; committed pages are retained"),
        ),
        Some(stop) => (
            SyncProgress::Stopped,
            format!(
                "Plugin {plugin} sync stopped by {} after {summary}; the next sync resumes from the stored cursor",
                stop.as_str()
            ),
        ),
        None => (
            SyncProgress::TraversedPartial,
            format!("Plugin {plugin} sync finished: {summary}"),
        ),
    };
    started_output(
        row.connection_id,
        StartedOutput {
            message,
            data_revision: row.data_revision,
            progress,
            status: status(plugin.as_str(), stats),
            stop,
        },
    )
}
