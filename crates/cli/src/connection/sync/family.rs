#![doc = "Sync action for the full flag, effective stop of a family run, and CLI output for a family that stopped early or started."]

use std::error::Error;

use clams_engine::connections::{
    ConnectionSyncAction, ConnectionSyncError, ConnectionSyncRow, SyncStop,
};

use super::{
    FamilySyncResult,
    facade::{EarlyFamilyStop, check_family_row, early_family_stop},
};
use crate::{
    connection::sync_control::{SyncOutput, SyncProgress, sync_output},
    storage::{CliResult, Output},
};

#[doc = r" Select the sync action for the `--full` flag."]
pub(super) const fn sync_action(full: bool) -> ConnectionSyncAction {
    if full {
        ConnectionSyncAction::Full
    } else {
        ConnectionSyncAction::Resume
    }
}

#[doc = r" The error for a row whose family detail does not belong to the requested family:"]
#[doc = r" the row's own failure when it has one, otherwise an internal error."]
pub(in crate::connection) fn mismatched_detail(row: &ConnectionSyncRow) -> Box<dyn Error> {
    match check_family_row(row) {
        Err(error) => error,
        Ok(()) => Box::new(ConnectionSyncError::Internal),
    }
}

#[doc = r" The stop that explains a started run: the row's stop, or cancellation"]
#[doc = r" observed by the family workflow."]
pub(in crate::connection) fn effective_stop(
    row: &ConnectionSyncRow,
    cancelled: bool,
) -> Option<SyncStop> {
    row.stop
        .or_else(|| cancelled.then_some(SyncStop::Cancelled))
}

#[doc = r" What a family reports when its sync stopped before any step ran."]
pub(in crate::connection) struct EarlyStop {
    pub typed_prestart: bool,
    pub progress: SyncProgress,
    pub message: String,
}

#[doc = r" Render a sync that stopped before starting, when the row qualifies for it."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns an error when the output cannot be rendered."]
pub(in crate::connection) fn early_stop_output(
    result: &FamilySyncResult<'_>,
    early: EarlyStop,
) -> CliResult<Option<Output>> {
    let row = &result.row;
    early_family_stop(EarlyFamilyStop {
        row,
        typed_prestart: early.typed_prestart,
        output: SyncOutput {
            message: early.message,
            row,
            label: result.connection_label.as_deref(),
            disposition: result.disposition,
            progress: early.progress,
            stop: row.stop,
        },
    })
}

#[doc = r" What a family reports for a sync that attempted work."]
pub(in crate::connection) struct StartedOutput {
    pub message: String,
    pub progress: SyncProgress,
    pub stop: Option<SyncStop>,
}

#[doc = r" Render a sync that attempted work."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns an error when the output cannot be rendered."]
pub(in crate::connection) fn started_output(
    result: &FamilySyncResult<'_>,
    started: StartedOutput,
) -> CliResult<Output> {
    sync_output(SyncOutput {
        message: started.message,
        row: &result.row,
        label: result.connection_label.as_deref(),
        disposition: result.disposition,
        progress: started.progress,
        stop: started.stop,
    })
}
