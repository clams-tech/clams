#![doc = "Drives one LND sync and maps its progress to a family outcome."]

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
    connections::{LndSyncProgress, LndSyncSession, LndSyncStats, SyncStop},
};

struct Archived {
    stats: LndSyncStats,
    completed: bool,
    stop: Option<SyncStop>,
    error: Option<ConnectionSyncError>,
}

fn failed(error: ConnectionSyncError) -> FamilyDriveOutcome {
    FamilyDriveOutcome {
        authenticated_peer: None,
        status: ConnectionSyncStatus::Failed,
        family_detail: None,
        stop: None,
        error_code: Some(error),
    }
}

impl From<LndSyncProgress> for StepEnd {
    fn from(progress: LndSyncProgress) -> Self {
        match progress {
            LndSyncProgress::Advanced => Self::Advanced,
            LndSyncProgress::TraversedPartial => Self::Traversed,
            LndSyncProgress::Cancelled => Self::Cancelled,
            LndSyncProgress::RetryableFailure => {
                Self::Failed(ConnectionSyncError::ProviderFailure(None))
            }
        }
    }
}

fn archived(result: Archived) -> FamilyDriveOutcome {
    if let Some(error) = result.error {
        return failed(error);
    }
    FamilyDriveOutcome {
        authenticated_peer: None,
        status: if result.stop.is_some() {
            ConnectionSyncStatus::Limited
        } else {
            ConnectionSyncStatus::Completed
        },
        family_detail: Some(ConnectionSyncFamilyDetail::LndArchive {
            stats: result.stats,
            completed: result.completed,
            chain_fill: None,
        }),
        stop: result.stop,
        error_code: None,
    }
}

#[doc = "Runs one cursor-driven LND sync into the archive: steps until traversed, stopped or failed."]
pub(in crate::connections::sync::lightning) fn drive_archive(
    engine: &mut Engine,
    mut session: LndSyncSession,
    source: &mut SourceDrive<'_, '_>,
) -> FamilyDriveOutcome {
    let run = run_archive_steps(source, |completion, execution| {
        match session.sync_step(engine, completion, execution) {
            Ok(progress) => StepEnd::from(progress),
            Err(error) => failure_end(error.admission(), || map_error(&error)),
        }
    });
    let mut outcome = archived(Archived {
        stats: session.sync_stats().clone(),
        completed: run.completed,
        stop: run.stop,
        error: run.error,
    });
    outcome.authenticated_peer = session.authenticated_pairing_peer();
    outcome
}
