#![doc = "JSON status and messages for a family sync's chain, LND and Core Lightning archive outcomes."]

use clams_engine::connections::{
    ConnectionSyncFamilyDetail, CoreLnSyncStats, LndSyncStats, PluginSyncStats, SyncStop,
    chain_sync::{ChainSyncKind, ChainSyncOutcome, Coverage},
};
use clams_ledger::ConnectionId;
use serde_json::{Value, json};

use super::{FamilySyncResult, facade::check_family_row};
use crate::{
    connection::sync_control::{SyncOutput, SyncProgress, sync_output},
    storage::{CliResult, Output},
};

#[doc = r" Safe per-row family status JSON shared by single- and multi-connection sync receipts."]
pub(super) fn detail_json(detail: Option<&ConnectionSyncFamilyDetail>) -> Value {
    match detail {
        Some(ConnectionSyncFamilyDetail::Archive { outcome }) => status_json(outcome),
        Some(ConnectionSyncFamilyDetail::LndArchive {
            stats, completed, ..
        }) => lnd_status_json(stats, *completed),
        Some(ConnectionSyncFamilyDetail::CoreLnArchive { stats, completed }) => {
            core_ln_status_json(stats, *completed)
        }
        Some(ConnectionSyncFamilyDetail::Plugin { plugin, stats, .. }) => {
            plugin_status_json(plugin.as_str(), stats)
        }
        Some(ConnectionSyncFamilyDetail::Phoenixd { status, .. }) => json!(status),
        Some(ConnectionSyncFamilyDetail::Nwc { status, .. }) => json!(status),
        Some(_) | None => Value::Null,
    }
}

const fn kind_name(kind: ChainSyncKind) -> &'static str {
    match kind {
        ChainSyncKind::Scan => "scan",
        ChainSyncKind::Refresh => "refresh",
        ChainSyncKind::Reorg => "reorg",
        _ => "unknown",
    }
}

fn status_json(outcome: &ChainSyncOutcome) -> Value {
    json!({
        "path": kind_name(outcome.kind),
        "stop_reason": outcome.stop_reason.as_str(),
        "tip_height": outcome.tip.height,
        "commits": outcome.stats.commits,
        "scripts_queried": outcome.stats.scripts_queried,
        "transactions_fetched": outcome.stats.transactions_fetched,
        "headers_fetched": outcome.stats.headers_fetched,
    })
}

fn plugin_status_json(plugin: &str, stats: &PluginSyncStats) -> Value {
    json!({
        "plugin": plugin,
        "pages": stats.pages,
        "records": stats.records,
        "remapped": stats.remapped,
        "full_resync": stats.full_resync,
        "completed": stats.completed,
    })
}

#[doc = r" Render an archive-backed Electrum sync, or `None` when the row belongs to another path."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns the row's failure, or an error when the output cannot be rendered."]
pub(in crate::connection) fn archive_output(
    connection_id: ConnectionId,
    label: &str,
    result: &FamilySyncResult<'_>,
) -> CliResult<Option<Output>> {
    let row = &result.row;
    if let Some(ConnectionSyncFamilyDetail::LndArchive { stats, .. }) = row.family_detail.as_ref() {
        return lightning_output(
            connection_id,
            result,
            Archived {
                label: "LND",
                checkpoints: stats.checkpoints,
                records: stats.records,
            },
        )
        .map(Some);
    }
    if let Some(ConnectionSyncFamilyDetail::CoreLnArchive { stats, .. }) =
        row.family_detail.as_ref()
    {
        return lightning_output(
            connection_id,
            result,
            Archived {
                label: "Core Lightning",
                checkpoints: stats.checkpoints,
                records: stats.records,
            },
        )
        .map(Some);
    }
    let Some(ConnectionSyncFamilyDetail::Archive { outcome }) = row.family_detail.as_ref() else {
        return Ok(None);
    };
    check_family_row(row)?;
    let display_name = result.connection_label.as_deref().map_or_else(
        || connection_id.to_string(),
        |name| format!("{name} ({connection_id})"),
    );
    let (message, progress) = match row.stop {
        Some(SyncStop::Cancelled) => (
            format!(
                "Sync cancelled for {label} connection {display_name}; committed checkpoints are retained and the next sync resumes"
            ),
            SyncProgress::Cancelled,
        ),
        Some(_) => (
            format!(
                "Sync of {label} connection {display_name} stopped at the wall-time bound; committed checkpoints are retained and the next sync resumes"
            ),
            SyncProgress::Limited,
        ),
        None => (
            format!(
                "Synced {label} connection {display_name} ({}); {} checkpoints committed",
                kind_name(outcome.kind),
                outcome.stats.commits
            ),
            if outcome.coverage == Coverage::Complete {
                SyncProgress::Completed
            } else {
                SyncProgress::Limited
            },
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
    .map(Some)
}

fn lnd_status_json(stats: &LndSyncStats, completed: bool) -> Value {
    json!({
        "path": "cursor",
        "completed": completed,
        "streams": stats.streams.iter().map(|stream| stream.as_str()).collect::<Vec<_>>(),
        "records_written": stats.records,
        "checkpoints_committed": stats.checkpoints,
    })
}

fn core_ln_status_json(stats: &CoreLnSyncStats, completed: bool) -> Value {
    json!({
        "path": "cursor",
        "completed": completed,
        "streams": stats.streams.iter().map(|stream| stream.as_str()).collect::<Vec<_>>(),
        "records_written": stats.records,
        "checkpoints_committed": stats.checkpoints,
    })
}

#[derive(Clone, Copy)]
struct Archived {
    label: &'static str,
    checkpoints: u32,
    records: u64,
}

fn lightning_output(
    connection_id: ConnectionId,
    result: &FamilySyncResult<'_>,
    archived: Archived,
) -> CliResult<Output> {
    let row = &result.row;
    check_family_row(row)?;
    let label = archived.label;
    let display_name = result.connection_label.as_deref().map_or_else(
        || connection_id.to_string(),
        |name| format!("{name} ({connection_id})"),
    );
    let (message, progress) = match row.stop {
        Some(SyncStop::Cancelled) => (
            format!(
                "Sync cancelled for {label} connection {display_name}; {} checkpoints are committed and the next sync resumes from the stored cursors",
                archived.checkpoints
            ),
            SyncProgress::Cancelled,
        ),
        Some(_) => (
            format!(
                "Sync of {label} connection {display_name} stopped at the wall-time bound; {} checkpoints are committed and the next sync resumes from the stored cursors",
                archived.checkpoints
            ),
            SyncProgress::Limited,
        ),
        None => (
            format!(
                "Synced {label} connection {display_name}; {} records written in {} checkpoints",
                archived.records, archived.checkpoints
            ),
            SyncProgress::Completed,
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
