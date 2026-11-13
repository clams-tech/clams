#![doc = "Drives one Core Lightning sync and maps its progress to a family outcome."]

use super::super::super::model::{
    ConnectionSyncError, ConnectionSyncFamilyDetail, ConnectionSyncStatus,
};
use super::super::super::prepare::SourceDrive;
use super::super::super::run::FamilyDriveOutcome;
use super::super::{StepEnd, failure_end, run_archive_steps};
use super::map_error;
use crate::connections::node_connection::NodeFailure;
use crate::{
    Engine,
    connections::{CoreLnSyncProgress, CoreLnSyncSession, CoreLnSyncStats, SyncStop},
};

struct Archived {
    stats: CoreLnSyncStats,
    completed: bool,
    stop: Option<SyncStop>,
    error: Option<ConnectionSyncError>,
}

const fn outcome(status: ConnectionSyncStatus) -> FamilyDriveOutcome {
    FamilyDriveOutcome {
        authenticated_peer: None,
        status,
        family_detail: None,
        stop: None,
        error_code: None,
    }
}

impl From<CoreLnSyncProgress> for StepEnd {
    fn from(progress: CoreLnSyncProgress) -> Self {
        match progress {
            CoreLnSyncProgress::Advanced => Self::Advanced,
            CoreLnSyncProgress::TraversedPartial => Self::Traversed,
            CoreLnSyncProgress::Cancelled => Self::Cancelled,
            CoreLnSyncProgress::RetryableFailure => {
                Self::Failed(ConnectionSyncError::ProviderFailure(None))
            }
        }
    }
}

fn archived(result: Archived) -> FamilyDriveOutcome {
    if let Some(error) = result.error {
        return FamilyDriveOutcome {
            authenticated_peer: None,
            error_code: Some(error),
            ..outcome(ConnectionSyncStatus::Failed)
        };
    }
    FamilyDriveOutcome {
        authenticated_peer: None,
        status: if result.stop.is_some() {
            ConnectionSyncStatus::Limited
        } else {
            ConnectionSyncStatus::Completed
        },
        family_detail: Some(ConnectionSyncFamilyDetail::CoreLnArchive {
            stats: result.stats,
            completed: result.completed,
        }),
        stop: result.stop,
        ..outcome(ConnectionSyncStatus::Completed)
    }
}

#[doc = "Runs one cursor-driven Core Lightning sync into the archive: steps until traversed, stopped or failed."]
pub(in crate::connections::sync::lightning) fn drive_archive(
    engine: &mut Engine,
    mut session: CoreLnSyncSession,
    source: &mut SourceDrive<'_, '_>,
) -> FamilyDriveOutcome {
    let run = run_archive_steps(source, |completion, execution| {
        match session.sync_step(engine, completion, execution) {
            Ok(progress) => StepEnd::from(progress),
            Err(error) => failure_end(error.admission(), || map_error(&error)),
        }
    });
    let result = Archived {
        stats: session.sync_stats().clone(),
        completed: run.completed,
        stop: run.stop,
        error: run.error,
    };
    archived(result)
}
