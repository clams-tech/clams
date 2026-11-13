#![doc = "Drives one Phoenixd sync under generic connection sync."]

mod outcome;
mod step;

use super::super::super::{prepare::SourceDrive, run::FamilyDriveOutcome};
use crate::{
    Engine,
    connections::{
        NativeSyncProgress, PhoenixdRuntimeAccess, PhoenixdSyncSession, PhoenixdSyncStatus,
        SyncStop,
    },
};

struct PhoenixdDrive {
    connection_id: clams_ledger::ConnectionId,
    session: PhoenixdSyncSession,
    status: PhoenixdSyncStatus,
    progress: Option<NativeSyncProgress>,
    stop: Option<SyncStop>,
}

pub(in crate::connections::sync::lightning) fn drive(
    engine: &mut Engine,
    session: PhoenixdSyncSession,
    access: Option<&PhoenixdRuntimeAccess>,
    status: PhoenixdSyncStatus,
    source: &mut SourceDrive<'_, '_>,
) -> FamilyDriveOutcome {
    PhoenixdDrive {
        connection_id: source.connection_id(),
        session,
        status,
        progress: None,
        stop: None,
    }
    .run_steps(engine, access, source)
}
