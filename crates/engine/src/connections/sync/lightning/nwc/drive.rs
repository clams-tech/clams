#![doc = "Drives one NWC sync under generic connection sync."]

mod outcome;
mod step;

use super::super::super::{prepare::SourceDrive, run::FamilyDriveOutcome};
use crate::{
    Engine,
    connections::{ConnectionId, NativeSyncProgress, NwcSyncSession, NwcSyncStatus, SyncStop},
};

struct NwcDrive {
    connection_id: ConnectionId,
    session: NwcSyncSession,
    status: NwcSyncStatus,
    progress: Option<NativeSyncProgress>,
    stop: Option<SyncStop>,
}

pub(in crate::connections::sync::lightning) fn drive(
    engine: &mut Engine,
    connection_id: ConnectionId,
    session: NwcSyncSession,
    status: NwcSyncStatus,
    source: &mut SourceDrive<'_, '_>,
) -> FamilyDriveOutcome {
    NwcDrive {
        connection_id,
        session,
        status,
        progress: None,
        stop: None,
    }
    .run_steps(engine, source)
}
