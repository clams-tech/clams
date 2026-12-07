#![doc = "Runs prepared sources of a generic sync invocation and collects family outcomes."]

mod active;

use super::{
    model::{
        ConnectionSyncAction, ConnectionSyncDisposition, ConnectionSyncError,
        ConnectionSyncFamilyDetail, ConnectionSyncRequest, ConnectionSyncRow, ConnectionSyncStatus,
        ConnectionSyncSummary, FullPassOutcome,
    },
    prepare::{Prepared, PreparedFamily, SourceDrive},
};
use crate::progress::{OperationProgress, ProgressObserver, ProgressStage, notify};
use crate::{
    Engine,
    connections::{SyncExecution, SyncStop},
};
use clams_ledger::ConnectionId;
use std::time::Instant;

pub(super) struct FamilyDriveOutcome {
    pub(super) authenticated_peer: Option<bitcoin::secp256k1::PublicKey>,
    pub(super) status: ConnectionSyncStatus,
    pub(super) family_detail: Option<ConnectionSyncFamilyDetail>,
    pub(super) stop: Option<SyncStop>,
    pub(super) error_code: Option<ConnectionSyncError>,
}

#[doc = " A fresh invocation has no preselected identities, so failure to begin a source"]
#[doc = " signals an internal execution invariant rather than a row outcome."]
pub(super) fn run(
    engine: &mut Engine,
    prepared: Prepared,
    request: &ConnectionSyncRequest,
    execution: &mut SyncExecution<'_>,
    progress: &mut Option<&mut dyn ProgressObserver>,
) -> (
    ConnectionSyncSummary,
    std::collections::BTreeMap<ConnectionId, bitcoin::secp256k1::PublicKey>,
) {
    let span = tracing::info_span!(
        "connection_sync",
        full = matches!(request.action, ConnectionSyncAction::Full)
    );
    let _entered = span.enter();
    tracing::info!(selected_count = prepared.sources.len(), "sync started");

    let selected = prepared.sources.len();
    let total = u64::try_from(selected).unwrap_or(u64::MAX);
    let mut rows = Vec::with_capacity(selected);
    let mut stop_all = None;
    let mut peers = std::collections::BTreeMap::new();

    for (index, source) in prepared.sources.into_iter().enumerate() {
        notify(
            progress,
            OperationProgress::new(ProgressStage::SyncingConnection)
                .with_connection(source.descriptor.connection.id)
                .with_counts(u64::try_from(index).unwrap_or(u64::MAX), Some(total)),
        );
        let (row, peer) = run_source(engine, source, request, execution);
        if let Some(peer) = peer {
            peers.insert(row.connection_id, peer);
        }
        if row.stop.is_some() {
            stop_all = row.stop;
        }
        rows.push(row);
    }

    let disposition = disposition(&rows, stop_all, execution);
    tracing::info!(
        disposition = crate::logging::wire_name(disposition),
        "sync finished"
    );
    (
        ConnectionSyncSummary {
            selected,
            disposition,
            rows,
        },
        peers,
    )
}

fn run_source(
    engine: &mut Engine,
    source: super::prepare::PreparedSource,
    request: &ConnectionSyncRequest,
    execution: &mut SyncExecution<'_>,
) -> (ConnectionSyncRow, Option<bitcoin::secp256k1::PublicKey>) {
    let connection_id = source.descriptor.connection.id;
    let span = tracing::info_span!(
        "connection",
        connection_id = %connection_id,
        kind = source.descriptor.connection.kind.as_str()
    );
    let _entered = span.enter();
    let mut drive = SourceDrive::begin(execution, connection_id, request.invocation);
    let invocation_stop = drive.execution().time_stop(Instant::now());
    let (outcome, full_pass) = if invocation_stop.is_some() {
        (
            not_attempted(invocation_stop),
            unstarted_pass(request.action),
        )
    } else if let Some(outcome) = manual_outcome(&source) {
        (outcome, None)
    } else {
        active::run_active_source(
            engine,
            source.family,
            source.native,
            &mut drive,
            request.action,
        )
    };
    let peer = outcome.authenticated_peer;
    let row = finished_row(engine, &source.descriptor, outcome, full_pass);
    record_last_sync_error(engine, connection_id, &row, request.invocation.observed_at);
    (row, peer)
}

fn record_last_sync_error(
    engine: &mut Engine,
    connection_id: ConnectionId,
    row: &ConnectionSyncRow,
    observed_at: clams_source::Timestamp,
) {
    let update = match row.status {
        ConnectionSyncStatus::Failed => {
            let message = format_row_error(row);
            Some((message, observed_at.seconds()))
        }
        ConnectionSyncStatus::Completed
        | ConnectionSyncStatus::AdvancedPartial
        | ConnectionSyncStatus::NeedsReview => None,
        ConnectionSyncStatus::ImportRequired
        | ConnectionSyncStatus::Unconfigured
        | ConnectionSyncStatus::Limited
        | ConnectionSyncStatus::NotAttempted => return,
    };
    let arg = update
        .as_ref()
        .map(|(message, secs)| (message.as_str(), *secs));
    if let Err(error) = engine
        .store
        .set_connection_last_sync_error(connection_id, arg)
    {
        tracing::warn!(
            connection_id = %connection_id,
            error = %error,
            "persisting last_sync_error failed"
        );
    }
}

fn format_row_error(row: &ConnectionSyncRow) -> String {
    let detail = row
        .error_code
        .and_then(ConnectionSyncError::detail)
        .or_else(|| {
            row.family_detail
                .as_ref()
                .and_then(|detail| detail.failure().map(str::to_owned))
        });
    match (row.error_code, detail) {
        (Some(code), Some(detail)) => format!("{code}: {detail}"),
        (Some(code), None) => code.to_string(),
        (None, Some(detail)) => detail,
        (None, None) => "connection sync failed".to_owned(),
    }
}

#[doc = " The row of a finished source, with the connection's data revision after it."]
#[doc = " A revision that cannot be read fails a row that had no error of its own."]
pub(super) fn finished_row(
    engine: &Engine,
    descriptor: &crate::connections::ConnectionDescriptor,
    mut outcome: FamilyDriveOutcome,
    full_pass: Option<FullPassOutcome>,
) -> ConnectionSyncRow {
    let data_revision = match read_data_revision(engine, descriptor.connection.id) {
        Ok(revision) => Some(revision),
        Err(error) => {
            tracing::warn!(error = %error, "reading the data revision after sync failed");
            if outcome.error_code.is_none() {
                outcome.status = ConnectionSyncStatus::Failed;
                outcome.error_code = Some(ConnectionSyncError::Storage);
            }
            None
        }
    };
    let row = row_from_outcome(descriptor, outcome, data_revision, full_pass);
    tracing::info!(
        status = crate::logging::wire_name(row.status),
        error_code = row.error_code.map(ConnectionSyncError::code),
        stop = row.stop.map(crate::logging::wire_name),
        "connection synced"
    );
    row
}

#[doc = " The pass outcome of a source whose drive never started: incomplete under a full resync."]
pub(super) fn unstarted_pass(action: ConnectionSyncAction) -> Option<FullPassOutcome> {
    (action == ConnectionSyncAction::Full).then_some(FullPassOutcome::Incomplete)
}

fn read_data_revision(
    engine: &Engine,
    connection_id: ConnectionId,
) -> Result<u64, clams_storage_sqlite::api::StorageError> {
    engine
        .read()?
        .view()
        .connection_data_revision(connection_id)
}

const fn manual_outcome(source: &super::prepare::PreparedSource) -> Option<FamilyDriveOutcome> {
    match &source.family {
        PreparedFamily::ImportRequired => Some(FamilyDriveOutcome {
            authenticated_peer: None,
            status: ConnectionSyncStatus::ImportRequired,
            family_detail: None,
            stop: None,
            error_code: None,
        }),
        PreparedFamily::Unconfigured => Some(FamilyDriveOutcome {
            authenticated_peer: None,
            status: ConnectionSyncStatus::Unconfigured,
            family_detail: None,
            stop: None,
            error_code: None,
        }),
        PreparedFamily::Archive(_)
        | PreparedFamily::Liquid(_)
        | PreparedFamily::Lightning(_)
        | PreparedFamily::Plugin(_) => None,
    }
}

pub(super) fn disposition(
    rows: &[ConnectionSyncRow],
    stop_all: Option<SyncStop>,
    execution: &SyncExecution<'_>,
) -> ConnectionSyncDisposition {
    let any_failed = rows
        .iter()
        .any(|row| row.status == ConnectionSyncStatus::Failed);
    let any_succeeded = rows.iter().any(|row| {
        matches!(
            row.status,
            ConnectionSyncStatus::Completed
                | ConnectionSyncStatus::AdvancedPartial
                | ConnectionSyncStatus::NeedsReview
        )
    });
    if stop_all == Some(SyncStop::Cancelled)
        || execution.time_stop(Instant::now()) == Some(SyncStop::Cancelled)
    {
        ConnectionSyncDisposition::Cancelled
    } else if any_failed && any_succeeded {
        ConnectionSyncDisposition::Partial
    } else if any_failed {
        ConnectionSyncDisposition::Failed
    } else if rows
        .iter()
        .any(|row| row.status == ConnectionSyncStatus::NeedsReview)
    {
        ConnectionSyncDisposition::NeedsReview
    } else if rows.iter().any(|row| {
        matches!(
            row.status,
            ConnectionSyncStatus::Limited
                | ConnectionSyncStatus::ImportRequired
                | ConnectionSyncStatus::Unconfigured
        ) || row.stop.is_some()
    }) {
        ConnectionSyncDisposition::Limited
    } else {
        ConnectionSyncDisposition::Completed
    }
}

const fn not_attempted(stop: Option<SyncStop>) -> FamilyDriveOutcome {
    FamilyDriveOutcome {
        authenticated_peer: None,
        status: ConnectionSyncStatus::NotAttempted,
        family_detail: None,
        stop,
        error_code: None,
    }
}

fn row_from_outcome(
    descriptor: &crate::connections::ConnectionDescriptor,
    outcome: FamilyDriveOutcome,
    data_revision: Option<u64>,
    full_pass: Option<FullPassOutcome>,
) -> ConnectionSyncRow {
    ConnectionSyncRow {
        connection_id: descriptor.connection.id,
        kind: descriptor.connection.kind,
        status: outcome.status,
        data_revision,
        stop: outcome.stop,
        error_code: outcome.error_code,
        full_pass,
        family_detail: outcome.family_detail,
    }
}
