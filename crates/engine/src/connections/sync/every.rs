#![doc = "Syncs every active connection in turn, isolating each connection's failure as its own row."]

use std::time::Instant;

use super::{
    model::{
        ConnectionSyncError, ConnectionSyncRequest, ConnectionSyncRow, ConnectionSyncSelection,
        ConnectionSyncStatus, ConnectionSyncSummary, FullPassOutcome, SyncRequestReason,
    },
    prepare,
    run::{self, FamilyDriveOutcome},
};
use crate::{
    Engine,
    connections::{ConnectionDescriptor, SyncExecution, SyncStop},
};

#[doc = "Syncs each active connection as a one-connection invocation sharing `execution`."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = ""]
#[doc = "Returns the selection's error, or rejects material for a connection that is not"]
#[doc = "active, before any connection is prepared."]
pub(super) fn sync_every(
    engine: &mut Engine,
    request: &ConnectionSyncRequest,
    execution: &mut SyncExecution<'_>,
) -> Result<ConnectionSyncSummary, ConnectionSyncError> {
    let descriptors = prepare::select(engine, request.selection)?;
    if request.materials.iter().any(|reference| {
        !descriptors
            .iter()
            .any(|descriptor| descriptor.connection.id == reference.connection_id)
    }) {
        return Err(ConnectionSyncError::InvalidMaterial);
    }
    let mut rows = Vec::with_capacity(descriptors.len());
    let mut stop_all = None;
    for descriptor in &descriptors {
        let row = sync_connection(engine, request, descriptor, execution);
        if row.stop.is_some() {
            stop_all = row.stop;
        }
        rows.push(row);
    }
    Ok(ConnectionSyncSummary {
        selected: rows.len(),
        disposition: run::disposition(&rows, stop_all, execution),
        rows,
    })
}

fn sync_connection(
    engine: &mut Engine,
    request: &ConnectionSyncRequest,
    descriptor: &ConnectionDescriptor,
    execution: &mut SyncExecution<'_>,
) -> ConnectionSyncRow {
    let id = descriptor.connection.id;
    if let Some(stop) = execution.time_stop(Instant::now()) {
        return outcome_row(
            engine,
            descriptor,
            (ConnectionSyncStatus::NotAttempted, Some(stop)),
            run::unstarted_pass(request.action),
        );
    }
    let one = ConnectionSyncRequest {
        tor_proxy: request.tor_proxy.clone(),
        material_lifecycle: request.material_lifecycle,
        selection: ConnectionSyncSelection::One(id),
        action: request.action,
        invocation: request.invocation,
        material_base: request.material_base.clone(),
        materials: request
            .materials
            .iter()
            .filter(|reference| reference.connection_id == id)
            .cloned()
            .collect(),
    };
    match super::sync_one(engine, &one, execution) {
        Ok(mut summary) => summary.rows.pop().unwrap_or_else(|| {
            failed_row(engine, descriptor, ConnectionSyncError::Internal, request)
        }),
        Err(ConnectionSyncError::InvalidRequest(SyncRequestReason::ConnectionNotConfigured {
            ..
        })) => outcome_row(
            engine,
            descriptor,
            (ConnectionSyncStatus::Unconfigured, None),
            None,
        ),
        Err(error) => failed_row(engine, descriptor, error, request),
    }
}

fn outcome_row(
    engine: &Engine,
    descriptor: &ConnectionDescriptor,
    (status, stop): (ConnectionSyncStatus, Option<SyncStop>),
    full_pass: Option<FullPassOutcome>,
) -> ConnectionSyncRow {
    run::finished_row(
        engine,
        descriptor,
        FamilyDriveOutcome {
            authenticated_peer: None,
            status,
            family_detail: None,
            stop,
            error_code: None,
        },
        full_pass,
    )
}

fn failed_row(
    engine: &Engine,
    descriptor: &ConnectionDescriptor,
    error: ConnectionSyncError,
    request: &ConnectionSyncRequest,
) -> ConnectionSyncRow {
    run::finished_row(
        engine,
        descriptor,
        FamilyDriveOutcome {
            authenticated_peer: None,
            status: ConnectionSyncStatus::Failed,
            family_detail: None,
            stop: None,
            error_code: Some(error),
        },
        run::unstarted_pass(request.action),
    )
}
