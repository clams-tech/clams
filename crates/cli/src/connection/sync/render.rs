#![doc = r" Rendering of sync summaries and failures."]

use clams_engine::connections::{
    ConnectionSyncDisposition, ConnectionSyncError, ConnectionSyncFamilyDetail, ConnectionSyncRow,
    ConnectionSyncStatus, ConnectionSyncSummary, SyncRequestReason, SyncStop,
};
use clams_ledger::ConnectionId;
use serde_json::{Map, Value, json};
use std::{collections::BTreeMap, error::Error, fmt::Write as _};

use super::FamilySyncResult;
use crate::{
    connection::sync_control::JOURNALS_NEXT,
    storage::{CliResult, Output, record_output},
};

#[doc = r" The versioned JSON schema name of every connection sync result."]
const SCHEMA: &str = "clams.connection-sync.v1";

#[doc = r" Serializes a sync summary as `clams.connection-sync.v1`, attaching each row's label,"]
#[doc = r" family `detail`, per-row `next_command` and the top-level `next_command`."]
pub(in crate::connection) fn summary_json(
    selected: usize,
    disposition: ConnectionSyncDisposition,
    rows: &[ConnectionSyncRow],
    connection_labels: &BTreeMap<ConnectionId, String>,
    override_stop: Option<SyncStop>,
    next: Option<&str>,
) -> CliResult<Value> {
    let mut encoded_rows = Vec::with_capacity(rows.len());
    for row in rows {
        let mut encoded = serde_json::to_value(row)?;
        let object = encoded
            .as_object_mut()
            .ok_or(ConnectionSyncError::Internal)?;
        if let Some(stop) = override_stop
            && row.stop.is_none()
        {
            object.insert("stop".to_owned(), json!(stop));
        }
        object.insert(
            "label".to_owned(),
            json!(connection_labels.get(&row.connection_id)),
        );
        object.insert(
            "next_command".to_owned(),
            json!(row_next_command(row, override_stop)),
        );
        object.insert(
            "detail".to_owned(),
            super::archive::detail_json(row.family_detail.as_ref()),
        );
        encoded_rows.push(encoded);
    }
    Ok(json!({
        "schema": SCHEMA,
        "selected": selected,
        "disposition": disposition,
        "next_command": next,
        "rows": encoded_rows,
    }))
}

#[doc = r" Executable recovery or follow-up command for one sync row, if any."]
pub(in crate::connection) fn row_next_command(
    row: &ConnectionSyncRow,
    override_stop: Option<SyncStop>,
) -> Option<String> {
    let id = row.connection_id;
    let stop = row.stop.or(override_stop);
    match row.status {
        ConnectionSyncStatus::Unconfigured => Some(format!("clams connection update {id} --help")),
        ConnectionSyncStatus::ImportRequired => {
            Some(format!("clams connection import {id} --help"))
        }
        ConnectionSyncStatus::Limited | ConnectionSyncStatus::AdvancedPartial
            if stop != Some(SyncStop::Cancelled) && row.error_code.is_none() =>
        {
            Some(format!("clams connection sync {id}"))
        }
        ConnectionSyncStatus::NotAttempted
            if stop.is_some() && stop != Some(SyncStop::Cancelled) && row.error_code.is_none() =>
        {
            Some(format!("clams connection sync {id}"))
        }
        ConnectionSyncStatus::Failed => Some(failed_row_next_command(row)),
        ConnectionSyncStatus::NeedsReview => Some("clams journals process".to_owned()),
        ConnectionSyncStatus::Completed
        | ConnectionSyncStatus::Limited
        | ConnectionSyncStatus::AdvancedPartial
        | ConnectionSyncStatus::NotAttempted
        | _ => None,
    }
}

fn failed_row_next_command(row: &ConnectionSyncRow) -> String {
    let id = row.connection_id;
    if plugin_failure(row).is_some_and(|text| text.contains("authorize")) {
        return format!("clams connection authorize {id}");
    }
    match row.error_code {
        Some(
            ConnectionSyncError::RuntimeAccessRequired
            | ConnectionSyncError::CredentialAuthority(_),
        ) => format!("clams connection update {id} --help"),
        Some(ConnectionSyncError::ChainChanged) => format!("clams connection sync {id} --full"),
        _ => format!("clams connection get {id}"),
    }
}

#[doc = r" The next command a user or agent should run after this sync outcome."]
pub(in crate::connection) fn next_command(
    rows: &[ConnectionSyncRow],
    selected_single: Option<ConnectionId>,
    override_stop: Option<SyncStop>,
) -> Option<String> {
    let needs_resume = rows.iter().any(|row| {
        let stop = row.stop.or(override_stop);
        stop != Some(SyncStop::Cancelled)
            && row.error_code.is_none()
            && (matches!(
                row.status,
                ConnectionSyncStatus::Limited | ConnectionSyncStatus::AdvancedPartial
            ) || (row.status == ConnectionSyncStatus::NotAttempted && stop.is_some()))
    });
    if needs_resume {
        return Some(match selected_single {
            Some(id) => format!("clams connection sync {id}"),
            None => "clams connection sync".to_owned(),
        });
    }
    if rows.iter().any(|row| reached_provider(row.status)) {
        return Some("clams journals process".to_owned());
    }
    rows.iter()
        .find_map(|row| row_next_command(row, override_stop))
}

#[doc = r" Renders a sync of every connection: one line per connection, with what a `--full` sync did to"]
#[doc = r" each archive, or one JSON result."]
pub(super) fn every_summary(
    summary: &ConnectionSyncSummary,
    full: bool,
    source_labels: &BTreeMap<ConnectionId, String>,
    connection_labels: &BTreeMap<ConnectionId, String>,
) -> CliResult<Output> {
    let (heading, exit_code, outcome) = disposition_summary(summary.disposition);
    let mut message = heading.to_owned();
    for row in &summary.rows {
        let name = connection_labels
            .get(&row.connection_id)
            .cloned()
            .unwrap_or_else(|| row.connection_id.to_string());
        write!(message, "\n{name} ({}): ", row.kind.as_str())?;
        if let Some(outcome) = super::full::outcome(row.full_pass).filter(|_| full) {
            message.push_str(outcome);
            message.push_str("; ");
        }
        message.push_str(&row_outcome(
            row,
            source_labels.get(&row.connection_id).map(String::as_str),
        ));
    }
    let next = next_command(&summary.rows, None, None);
    if let Some(command) = next.as_deref() {
        message.push('\n');
        if command.starts_with("clams connection sync") {
            write!(message, "Next: run {command} to resume.")?;
        } else if command == "clams journals process" {
            message.push_str(JOURNALS_NEXT);
        } else {
            write!(message, "Next: {command}")?;
        }
    }
    let value = summary_json(
        summary.selected,
        summary.disposition,
        &summary.rows,
        connection_labels,
        None,
        next.as_deref(),
    )?;
    let mut result = record_output(message, value)?;
    result.exit_code = exit_code;
    result.report_hint = summary.rows.iter().any(|row| {
        row.error_code
            .is_some_and(ConnectionSyncError::is_unexpected)
    });
    result.outcome = outcome;
    Ok(result)
}

const fn disposition_summary(
    disposition: ConnectionSyncDisposition,
) -> (&'static str, u8, crate::storage::CommandOutcome) {
    match disposition {
        ConnectionSyncDisposition::Cancelled => (
            "Connection sync was cancelled",
            130,
            crate::storage::CommandOutcome::Cancelled,
        ),
        ConnectionSyncDisposition::Failed => (
            "One or more connection syncs failed",
            1,
            crate::storage::CommandOutcome::Failed,
        ),
        ConnectionSyncDisposition::NeedsReview => (
            "Connection sync completed with review outcomes",
            0,
            crate::storage::CommandOutcome::Partial,
        ),
        ConnectionSyncDisposition::Limited => (
            "Connection sync stopped before every source finished",
            0,
            crate::storage::CommandOutcome::Partial,
        ),
        ConnectionSyncDisposition::Completed | _ => (
            "Connection sync completed",
            0,
            crate::storage::CommandOutcome::Succeeded,
        ),
    }
}

#[doc = r" Whether a row's sync contacted its provider and so may have archived new facts."]
const fn reached_provider(status: ConnectionSyncStatus) -> bool {
    matches!(
        status,
        ConnectionSyncStatus::Completed
            | ConnectionSyncStatus::AdvancedPartial
            | ConnectionSyncStatus::NeedsReview
            | ConnectionSyncStatus::Limited
    )
}

fn row_outcome(row: &ConnectionSyncRow, source_label: Option<&str>) -> String {
    let stop = row.stop.map_or("an interruption", SyncStop::as_str);
    match row.status {
        ConnectionSyncStatus::Completed => "completed".to_owned(),
        ConnectionSyncStatus::AdvancedPartial => {
            "advanced; run connection sync again to continue".to_owned()
        }
        ConnectionSyncStatus::NeedsReview => "completed with outcomes to review".to_owned(),
        ConnectionSyncStatus::Limited => format!("stopped by {stop}; resumes on the next run"),
        ConnectionSyncStatus::NotAttempted => {
            format!("not started before {stop}; resumes on the next run")
        }
        ConnectionSyncStatus::ImportRequired => {
            "skipped; import-only, use connection import".to_owned()
        }
        ConnectionSyncStatus::Unconfigured => format!(
            "skipped; not configured, run connection update {}",
            row.connection_id
        ),
        ConnectionSyncStatus::Failed => match row.error_code {
            Some(_) if let Some(failure) = plugin_failure(row) => format!("failed: {failure}"),
            Some(error) => {
                let message = source_label.map_or_else(
                    || error.to_string(),
                    |label| error.with_source_label(label.to_owned()).to_string(),
                );
                error.detail().map_or_else(
                    || format!("failed: {message}"),
                    |detail| format!("failed: {message}: {detail}"),
                )
            }
            None => "failed".to_owned(),
        },
        _ => "unknown".to_owned(),
    }
}

#[doc = r" The redacted failure text a plugin connection's row carries, naming the plugin or the"]
#[doc = r" authorization the connection needs."]
fn plugin_failure(row: &ConnectionSyncRow) -> Option<&str> {
    let Some(ConnectionSyncFamilyDetail::Plugin { failure, .. }) = row.family_detail.as_ref()
    else {
        return None;
    };
    failure.as_deref()
}

pub(super) fn setup_error(error_code: &'static str, cancelled: bool) -> CliResult<Output> {
    let value = json!({
        "schema": SCHEMA,
        "selected": null,
        "rows": [],
        "disposition": "failed",
        "error_code": error_code,
    });
    let mut result = record_output(
        "Connection sync failed; inspect error_code in the JSON result",
        value,
    )?;
    result.exit_code = if cancelled { 130 } else { 1 };
    result.outcome = if cancelled {
        crate::storage::CommandOutcome::Cancelled
    } else {
        crate::storage::CommandOutcome::Failed
    };
    Ok(result)
}

#[doc = r" The failed-disposition JSON body for an Engine error, shared by generic and"]
#[doc = r" kind-specific sync."]
pub(super) fn failed_value(error: ConnectionSyncError) -> Value {
    let mut value = Map::from_iter([
        ("schema".to_owned(), json!(SCHEMA)),
        ("selected".to_owned(), Value::Null),
        ("rows".to_owned(), json!([])),
        ("disposition".to_owned(), json!("failed")),
        ("error_code".to_owned(), json!(error)),
        (
            "error_reason".to_owned(),
            json!(error.request_reason().map(SyncRequestReason::code)),
        ),
    ]);
    if let Some(detail) = error.detail() {
        value.insert("error_detail".to_owned(), json!(detail));
    }
    Value::Object(value)
}

#[doc = r" Attach the failure reported on stderr to a failed-disposition output."]
pub(super) fn failed_output(
    rendered: CliResult<Output>,
    failure: Box<dyn Error>,
) -> CliResult<Output> {
    let mut output = rendered?;
    output.failure = Some(failure);
    Ok(output)
}

#[doc = r" Attach the failure reported on stderr to a failed-disposition output."]
pub(super) fn with_failure<T>(
    rendered: CliResult<Output>,
    failure: Box<dyn Error>,
) -> CliResult<Result<T, Output>> {
    failed_output(rendered, failure).map(Err)
}

#[doc = r" A kind-specific sync's Engine failure: the generic failed body on stdout under"]
#[doc = r" `--json`, and the Engine error on stderr."]
pub(super) fn family_engine_error<T>(
    error: ConnectionSyncError,
    cancelled: bool,
) -> CliResult<Result<T, Output>> {
    with_failure(engine_error(error, cancelled), Box::new(error))
}

#[doc = r" A started kind-specific sync's output, unless its row failed with `chain_changed` or"]
#[doc = r" credential authority: then the generic failed body goes on stdout under `--json`,"]
#[doc = r" beside the family's safe guidance on stderr. Other failures pass through unchanged."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns `rendered`'s failure for any other row, or an unrenderable failed body."]
pub(super) fn started_failure_output(
    result: &FamilySyncResult<'_>,
    rendered: CliResult<Output>,
) -> CliResult<Output> {
    match rendered {
        Err(failure) if let Some(error) = started_failure(result.row.error_code) => {
            let execution = &result.execution;
            let cancelled = execution.cancellation_token().is_cancelled();
            let mut output = engine_error(error, cancelled)?;
            output.failure = Some(failure);
            Ok(output)
        }
        rendered => rendered,
    }
}

fn started_failure(error: Option<ConnectionSyncError>) -> Option<ConnectionSyncError> {
    match error {
        Some(ConnectionSyncError::ChainChanged) => Some(ConnectionSyncError::ChainChanged),
        Some(error @ ConnectionSyncError::CredentialAuthority(_)) => Some(error),
        _ => None,
    }
}

pub(super) fn engine_error(error: ConnectionSyncError, cancelled: bool) -> CliResult<Output> {
    let value = failed_value(error);
    let message = if error == ConnectionSyncError::RuntimeAccessRequired {
        "No saved sync credentials are available. Save the connection's credential files with connection update; see `clams connection update --help`.".to_owned()
    } else {
        error.credential_authority().map_or_else(
            || format!("Connection sync failed: {error}"),
            |authority| format!("Connection sync failed: {authority}"),
        )
    };
    let mut result = record_output(message, value)?;
    result.exit_code = if cancelled { 130 } else { 1 };
    result.outcome = if cancelled {
        crate::storage::CommandOutcome::Cancelled
    } else {
        crate::storage::CommandOutcome::Failed
    };
    result.report_hint = !cancelled && error.is_unexpected();
    Ok(result)
}
