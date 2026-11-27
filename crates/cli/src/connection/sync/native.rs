#![doc = r" Shared sync output for native-archive families (Phoenixd, NWC) that resume from stored cursors."]

use clams_engine::connections::{
    ConnectionSyncError, ConnectionSyncFamilyDetail, ConnectionSyncRow, ConnectionSyncStatus,
    NativeSyncProgress, SyncStop,
};
use serde_json::Value;

use super::{
    FamilySyncResult,
    family::{
        EarlyStop, StartedOutput, early_stop_output, effective_stop, mismatched_detail,
        started_output,
    },
};
use crate::{
    connection::sync_control::SyncProgress,
    storage::{CliResult, Output},
};

#[doc = r" Family-specific words used in the shared messages."]
#[derive(Clone, Copy)]
pub(super) struct NativeFamily {
    #[doc = r" Display name, such as `NWC`."]
    pub(super) name: &'static str,
    #[doc = r" What the family archives, such as `transactions`."]
    pub(super) records: &'static str,
    #[doc = r" Sentence appended once the traversal finished."]
    pub(super) finished: &'static str,
}

#[doc = r" NWC's words in the shared messages."]
pub(super) const NWC: NativeFamily = NativeFamily {
    name: "NWC",
    records: "transactions",
    finished: "the next sync resumes from its stored created_at cursor",
};

#[doc = r" Phoenixd's words in the shared messages."]
pub(super) const PHOENIXD: NativeFamily = NativeFamily {
    name: "Phoenixd",
    records: "payments",
    finished: "native payments publish whole-satoshi journals; import a CSV export with connection import for exact millisatoshi accounting",
};

#[doc = r" Render one native-family sync: the stop before its first request, or its final outcome."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns an error for a failed sync or an output that cannot be rendered."]
pub(super) fn render(result: &FamilySyncResult<'_>, family: NativeFamily) -> CliResult<Output> {
    if let Some(output) = early_output(result, family)? {
        return Ok(output);
    }
    final_output(result, family)
}

#[doc = r" The family's own view of a sync row."]
struct NativeDetail {
    #[doc = r" Safe status JSON."]
    status: Value,
    #[doc = r" Last engine step result, when one ran."]
    progress: Option<NativeSyncProgress>,
}

fn detail(result: &FamilySyncResult<'_>) -> CliResult<Option<NativeDetail>> {
    match result.row.family_detail.as_ref() {
        Some(ConnectionSyncFamilyDetail::Phoenixd { status, progress }) => Ok(Some(NativeDetail {
            status: serde_json::json!(status),
            progress: *progress,
        })),
        Some(ConnectionSyncFamilyDetail::Nwc { status, progress }) => Ok(Some(NativeDetail {
            status: serde_json::json!(status),
            progress: *progress,
        })),
        None => Ok(None),
        Some(_) => Err(mismatched_detail(&result.row)),
    }
}

fn early_output(result: &FamilySyncResult<'_>, family: NativeFamily) -> CliResult<Option<Output>> {
    let row = &result.row;
    let (status, typed_prestart) = match detail(result)? {
        Some(detail) => (Some(detail.status), detail.progress.is_none()),
        None => (None, true),
    };
    let (progress, message) = match row.stop {
        Some(SyncStop::Cancelled) => (
            SyncProgress::Cancelled,
            format!(
                "Sync cancelled for {} connection {}; archived {} are retained",
                family.name, row.connection_id, family.records,
            ),
        ),
        Some(stop) => (
            SyncProgress::StoppedBeforeStart,
            format!(
                "{} sync stopped before its first request by {}; archived {} are retained",
                family.name,
                stop.as_str(),
                family.records,
            ),
        ),
        None => (
            SyncProgress::Limited,
            format!("{} sync did not start", family.name),
        ),
    };
    early_stop_output(
        row.connection_id,
        result,
        EarlyStop {
            status,
            typed_prestart,
            progress,
            message,
        },
    )
}

fn final_output(result: &FamilySyncResult<'_>, family: NativeFamily) -> CliResult<Output> {
    let row = &result.row;
    let Some(detail) = detail(result)? else {
        return Err(mismatched_detail(row));
    };
    super::facade::check_family_row(row)?;
    let stop = effective_stop(row, detail.progress == Some(NativeSyncProgress::Cancelled));
    let (progress_name, message) = match stop {
        Some(SyncStop::Cancelled) => (
            SyncProgress::Cancelled,
            format!(
                "Sync cancelled for {} connection {}; archived {} are retained",
                family.name, row.connection_id, family.records,
            ),
        ),
        Some(stop) => (
            if detail.progress.is_none() {
                SyncProgress::StoppedBeforeStart
            } else {
                SyncProgress::Stopped
            },
            format!(
                "{} sync stopped by {}; committed pages are retained and the next sync resumes from its cursors",
                family.name,
                stop.as_str()
            ),
        ),
        None => progress_presentation(row, family, detail.progress)?,
    };
    started_output(
        row.connection_id,
        StartedOutput {
            message,
            data_revision: None,
            progress: progress_name,
            status: detail.status,
            stop,
        },
    )
}

fn progress_presentation(
    row: &ConnectionSyncRow,
    family: NativeFamily,
    progress: Option<NativeSyncProgress>,
) -> CliResult<(SyncProgress, String)> {
    let completed = progress == Some(NativeSyncProgress::TraversedPartial)
        || row.status == ConnectionSyncStatus::Completed;
    if completed {
        return Ok((
            SyncProgress::TraversedPartial,
            format!(
                "{} sync traversed its configured bounds; {}",
                family.name, family.finished
            ),
        ));
    }
    match progress {
        Some(NativeSyncProgress::Advanced) => Ok((
            SyncProgress::Advanced,
            format!(
                "{} sync advanced; run connection sync again to resume",
                family.name
            ),
        )),
        Some(NativeSyncProgress::NetworkRequired) => Ok((
            SyncProgress::NetworkRequired,
            format!(
                "{} sync needs runtime access before its next request",
                family.name
            ),
        )),
        Some(NativeSyncProgress::TraversedPartial | NativeSyncProgress::Cancelled) | None => {
            Err(Box::new(ConnectionSyncError::Internal))
        }
    }
}
