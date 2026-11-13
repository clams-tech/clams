#![doc = "Lightning-family adapters of generic connection sync: Core Lightning, LND, NWC and Phoenixd."]

pub(in crate::connections::sync) mod core_ln;
pub(in crate::connections::sync) mod lnd;
pub(in crate::connections::sync) mod nwc;
pub(in crate::connections::sync) mod phoenixd;
mod prepare;

use crate::connections::{
    CoreLnSyncSession, CoreLnSyncStatus, LndSyncSession, LndSyncStatus, NwcSyncSession,
    NwcSyncStatus, PhoenixdRuntimeAccess, PhoenixdSyncSession, PhoenixdSyncStatus, SyncExecution,
    SyncStop,
};
use clams_ledger::ConnectionId;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

pub(super) struct DriveCompletion {
    pub(super) row_status: super::model::ConnectionSyncStatus,
    pub(super) error_code: Option<super::model::ConnectionSyncError>,
    pub(super) refresh_error: Option<super::model::ConnectionSyncError>,
}

impl DriveCompletion {
    pub(super) const fn new(
        row_status: super::model::ConnectionSyncStatus,
        error_code: Option<super::model::ConnectionSyncError>,
    ) -> Self {
        Self {
            row_status,
            error_code,
            refresh_error: None,
        }
    }
}

pub(super) enum PreparedLightning {
    CoreLn {
        connection_id: ConnectionId,
        session: CoreLnSyncSession,
        status: CoreLnSyncStatus,
    },
    Lnd {
        connection_id: ConnectionId,
        session: LndSyncSession,
        status: LndSyncStatus,
    },
    Nwc {
        connection_id: ConnectionId,
        session: NwcSyncSession,
        status: NwcSyncStatus,
    },
    Phoenixd {
        connection_id: ConnectionId,
        session: PhoenixdSyncSession,
        access: Option<PhoenixdRuntimeAccess>,
        status: PhoenixdSyncStatus,
    },
}

pub(super) fn prepare(
    engine: &crate::Engine,
    descriptor: &crate::connections::ConnectionDescriptor,
    request: &super::model::ConnectionSyncRequest,
    materials: &mut super::material::CapturedRuntimeMaterials,
) -> Result<PreparedLightning, super::model::ConnectionSyncError> {
    prepare::prepare(engine, descriptor, request, materials)
}

pub(super) fn recheck(
    engine: &crate::Engine,
    prepared: &PreparedLightning,
) -> Result<(), super::model::ConnectionSyncError> {
    prepare::recheck(engine, prepared)
}

pub(super) fn drive(
    engine: &mut crate::Engine,
    prepared: PreparedLightning,
    source: &mut super::prepare::SourceDrive<'_, '_>,
) -> super::run::FamilyDriveOutcome {
    match prepared {
        PreparedLightning::CoreLn { session, .. } => {
            core_ln::drive_archive(engine, session, source)
        }
        PreparedLightning::Lnd { session, .. } => lnd::drive_archive(engine, session, source),
        PreparedLightning::Nwc {
            connection_id,
            session,
            status,
        } => nwc::drive(engine, connection_id, session, status, source),
        PreparedLightning::Phoenixd {
            session,
            access,
            status,
            ..
        } => phoenixd::drive(engine, session, access.as_ref(), status, source),
    }
}

pub(super) struct StepSlot {
    pub(super) completed_at: clams_source::Timestamp,
}

pub(super) fn begin_step(
    source: &mut super::prepare::SourceDrive<'_, '_>,
    stop: &mut Option<SyncStop>,
) -> Result<StepSlot, Box<DriveCompletion>> {
    if let Some(reason) = pre_step_stop(source.execution()) {
        *stop = Some(reason);
        return Err(Box::new(DriveCompletion::new(
            super::model::ConnectionSyncStatus::Limited,
            None,
        )));
    }
    let completed_at = current_timestamp().map_err(|error| {
        Box::new(DriveCompletion::new(
            super::model::ConnectionSyncStatus::Failed,
            Some(error),
        ))
    })?;
    Ok(StepSlot { completed_at })
}

pub(super) fn pre_step_stop(execution: &SyncExecution<'_>) -> Option<SyncStop> {
    execution.time_stop(Instant::now())
}

pub(super) fn current_timestamp()
-> Result<clams_source::Timestamp, super::model::ConnectionSyncError> {
    let elapsed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .or(Err(super::model::ConnectionSyncError::Internal))?;
    clams_source::Timestamp::new(
        i64::try_from(elapsed.as_secs()).or(Err(super::model::ConnectionSyncError::Internal))?,
        elapsed.subsec_nanos(),
    )
    .or(Err(super::model::ConnectionSyncError::Internal))
}

pub(super) const fn base_outcome(
    status: super::model::ConnectionSyncStatus,
    family_detail: super::model::ConnectionSyncFamilyDetail,
    stop: Option<SyncStop>,
    error_code: Option<super::model::ConnectionSyncError>,
) -> super::run::FamilyDriveOutcome {
    super::run::FamilyDriveOutcome {
        authenticated_peer: None,
        status,
        family_detail: Some(family_detail),
        stop,
        error_code,
    }
}

pub(super) const fn preserve_refresh_error(
    mut outcome: super::run::FamilyDriveOutcome,
    refresh_error: Option<super::model::ConnectionSyncError>,
) -> super::run::FamilyDriveOutcome {
    if outcome.error_code.is_none()
        && let Some(error) = refresh_error
    {
        outcome.status = super::model::ConnectionSyncStatus::Failed;
        outcome.error_code = Some(error);
    }
    outcome
}

pub(super) const fn stop_from_error(
    error: &crate::connections::SyncAdmissionError,
) -> Option<SyncStop> {
    match error {
        crate::connections::SyncAdmissionError::Stopped(stop) => Some(*stop),
        crate::connections::SyncAdmissionError::NoCurrentSource
        | crate::connections::SyncAdmissionError::WrongSource { .. } => None,
    }
}

pub(super) enum StepEnd {
    Advanced,
    Traversed,
    Cancelled,
    Failed(super::model::ConnectionSyncError),
    Stopped(Option<SyncStop>, Option<super::model::ConnectionSyncError>),
}

pub(super) fn failure_end(
    admission: Option<&crate::connections::SyncAdmissionError>,
    mapped: impl FnOnce() -> super::model::ConnectionSyncError,
) -> StepEnd {
    match admission.and_then(stop_from_error) {
        Some(stop) => StepEnd::Stopped(Some(stop), None),
        None => StepEnd::Stopped(None, Some(mapped())),
    }
}

pub(super) struct ArchiveRun {
    pub(super) completed: bool,
    pub(super) stop: Option<SyncStop>,
    pub(super) error: Option<super::model::ConnectionSyncError>,
}

#[doc = "Steps an archive sync until it is traversed, stopped or failed, timestamping each step."]
pub(super) fn run_archive_steps(
    source: &mut super::prepare::SourceDrive<'_, '_>,
    mut step: impl FnMut(
        &crate::connections::node_connection::NodeSyncCompletion,
        &mut SyncExecution<'_>,
    ) -> StepEnd,
) -> ArchiveRun {
    let mut run = ArchiveRun {
        completed: false,
        stop: None,
        error: None,
    };
    loop {
        if let Some(stop) = pre_step_stop(source.execution()) {
            run.stop = Some(stop);
            break;
        }
        let completed_at = match current_timestamp() {
            Ok(timestamp) => timestamp,
            Err(error) => {
                run.error = Some(error);
                break;
            }
        };
        let completion = crate::connections::node_connection::NodeSyncCompletion { completed_at };
        match step(&completion, source.execution()) {
            StepEnd::Advanced => {}
            StepEnd::Traversed => {
                run.completed = true;
                break;
            }
            StepEnd::Cancelled => {
                run.stop = Some(SyncStop::Cancelled);
                break;
            }
            StepEnd::Failed(error) => {
                run.error = Some(error);
                break;
            }
            StepEnd::Stopped(reason, failure) => {
                (run.stop, run.error) = (reason, failure);
                break;
            }
        }
    }
    run
}
