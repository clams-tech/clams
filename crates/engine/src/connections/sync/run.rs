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
) -> (
    ConnectionSyncSummary,
    std::collections::BTreeMap<ConnectionId, bitcoin::secp256k1::PublicKey>,
) {
    #[cfg(debug_assertions)]
    let span = tracing::info_span!(
        target: "clams::diagnostics",
        "clams_operation",
        operation = "connection_sync",
        stage = "dispatch",
        outcome_class = tracing::field::Empty,
        work_items = prepared.sources.len(),
    );
    #[cfg(debug_assertions)]
    let _entered = span.enter();

    let selected = prepared.sources.len();
    let mut rows = Vec::with_capacity(selected);
    let mut stop_all = None;
    let mut peers = std::collections::BTreeMap::new();

    for source in prepared.sources {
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
    #[cfg(debug_assertions)]
    span.record("outcome_class", disposition_outcome_class(disposition));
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
        #[cfg(debug_assertions)]
        {
            let span = tracing::info_span!(
                target: "clams::diagnostics",
                "clams_operation",
                operation = "connection_sync",
                stage = "acquire",
                outcome_class = tracing::field::Empty,
                work_items = 1_u64,
            );
            let ran = span.in_scope(|| {
                active::run_active_source(
                    engine,
                    source.family,
                    source.native,
                    &mut drive,
                    request.action,
                )
            });
            span.record("outcome_class", source_outcome_class(&ran.0));
            ran
        }
        #[cfg(not(debug_assertions))]
        {
            active::run_active_source(
                engine,
                source.family,
                source.native,
                &mut drive,
                request.action,
            )
        }
    };
    let peer = outcome.authenticated_peer;
    (
        finished_row(engine, &source.descriptor, outcome, full_pass),
        peer,
    )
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
            tracing::warn!(target: "clams::diagnostics", %error, "reading the data revision after sync failed");
            if outcome.error_code.is_none() {
                outcome.status = ConnectionSyncStatus::Failed;
                outcome.error_code = Some(ConnectionSyncError::Storage);
            }
            None
        }
    };
    row_from_outcome(descriptor, outcome, data_revision, full_pass)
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

#[cfg(debug_assertions)]
const fn disposition_outcome_class(disposition: ConnectionSyncDisposition) -> &'static str {
    match disposition {
        ConnectionSyncDisposition::Completed => "succeeded",
        ConnectionSyncDisposition::Cancelled => "cancelled",
        ConnectionSyncDisposition::Failed => "failed",
        ConnectionSyncDisposition::NeedsReview | ConnectionSyncDisposition::Limited => "partial",
    }
}

#[cfg(debug_assertions)]
fn source_outcome_class(outcome: &FamilyDriveOutcome) -> &'static str {
    if outcome
        .stop
        .as_ref()
        .is_some_and(|stop| matches!(stop, SyncStop::Cancelled))
    {
        return "cancelled";
    }
    if outcome.status == ConnectionSyncStatus::Failed || outcome.error_code.is_some() {
        return "failed";
    }
    if outcome.stop.is_some() {
        return "partial";
    }
    match outcome.status {
        ConnectionSyncStatus::Failed => "failed",
        ConnectionSyncStatus::Completed => "succeeded",
        ConnectionSyncStatus::ImportRequired
        | ConnectionSyncStatus::Unconfigured
        | ConnectionSyncStatus::AdvancedPartial
        | ConnectionSyncStatus::NeedsReview
        | ConnectionSyncStatus::Limited
        | ConnectionSyncStatus::NotAttempted => "partial",
    }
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
    if stop_all == Some(SyncStop::Cancelled)
        || execution.time_stop(Instant::now()) == Some(SyncStop::Cancelled)
    {
        ConnectionSyncDisposition::Cancelled
    } else if rows
        .iter()
        .any(|row| row.status == ConnectionSyncStatus::Failed)
    {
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
