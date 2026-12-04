#![doc = "Chain-archive on-chain sync adapter with its per-sync script and request limits."]

use super::super::{
    material::CapturedRuntimeMaterials,
    model::{
        ConnectionSyncAction, ConnectionSyncError, ConnectionSyncFamilyDetail, ConnectionSyncStatus,
    },
    prepare::SourceDrive,
    run::FamilyDriveOutcome,
};
use super::{open_source_client, unix_seconds};

pub(super) mod failure;
use crate::{
    Engine, EngineRead,
    connections::{
        ConnectionDescriptor, SyncStop,
        address::archive_address,
        bitcoind_sync::{BitcoindSyncLimits, BitcoindSyncSpec, sync_bitcoind},
        chain_sync::{ArchivePlan, ChainSyncOutcome},
        electrum_sync::{ElectrumSyncLimits, ElectrumSyncSpec, sync_electrum},
        esplora_sync::{EsploraSyncLimits, EsploraSyncSpec, sync_esplora},
        onchain_source::{OnchainClient, resolve_onchain_source},
        wallet::archive_wallet,
    },
};
use clams_ledger::ConnectionId;
use clams_storage_sqlite::StopReason;
use clams_storage_sqlite::api::ConnectionKind;
use clams_storage_sqlite::api::catalogue::MAX_RESPONSE_BODY_BYTES;
use std::time::Instant;

#[doc = "Largest chain-source response a wallet or Address sync accepts."]
const MAX_RESPONSE_BYTES: usize = MAX_RESPONSE_BODY_BYTES;

#[doc = "Scripts a single sync may query before it ends with partial coverage."]
const MAX_SCRIPTS_PER_SYNC: u64 = 10_000_000;

#[doc = "Requests an Esplora sync keeps in flight."]
const ESPLORA_IN_FLIGHT: usize = 8;

#[doc = "Scripts queried per round, the pipeline maximum."]
const SCRIPTS_PER_ROUND: u32 = 256;

#[doc = "Scripts gathered per committed checkpoint."]
const SCRIPTS_PER_CHECKPOINT: u32 = 32_768;

#[doc = "An Electrum, Esplora or Bitcoin Core backed xpub, descriptor or Address connection that syncs into the chain archive."]
pub(in crate::connections::sync) struct PreparedArchive {
    connection_id: ConnectionId,
    pub(in crate::connections::sync) archive: ArchivePlan,
    client: OnchainClient,
    full: bool,
}

#[doc = "The chain-archive sync plan of the connection, or `None` for a connection kind that has none."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Fails when the connection's settings or its source cannot be resolved."]
pub(in crate::connections::sync) fn plan(
    read: &EngineRead<'_>,
    descriptor: &ConnectionDescriptor,
) -> Result<Option<ArchivePlan>, ConnectionSyncError> {
    match descriptor.connection.kind {
        ConnectionKind::Address => archive_address(read, descriptor)
            .map(Some)
            .map_err(|error| super::super::failure::map_preflight_error(&error)),
        ConnectionKind::XPub | ConnectionKind::Descriptor => archive_wallet(read, descriptor)
            .map(Some)
            .map_err(|error| super::super::failure::map_preflight_error(&error)),
        ConnectionKind::CoreLn
        | ConnectionKind::Lnd
        | ConnectionKind::Nwc
        | ConnectionKind::Phoenixd
        | ConnectionKind::Phoenix
        | ConnectionKind::Custom
        | ConnectionKind::River
        | ConnectionKind::LiquidDescriptor
        | ConnectionKind::Plugin
        | _ => Ok(None),
    }
}

#[doc = "Opens the source client of a connection's archive sync plan."]
pub(in crate::connections::sync) fn prepare(
    archive: ArchivePlan,
    connection_id: ConnectionId,
    action: ConnectionSyncAction,
    materials: &mut CapturedRuntimeMaterials,
    proxy: Option<&clams_source::proxy::TorProxy>,
) -> Result<PreparedArchive, ConnectionSyncError> {
    let client = open_source_client(
        &archive.source,
        MAX_RESPONSE_BYTES,
        materials,
        connection_id,
        proxy,
    )?;
    Ok(PreparedArchive {
        connection_id,
        archive,
        client,
        full: action == ConnectionSyncAction::Full,
    })
}

#[doc = "Fails with `StaleSource` when the connection's on-chain source changed since it was prepared."]
#[doc = ""]
#[doc = "The caller has already checked that the connection itself is unchanged, so its plan is too."]
pub(in crate::connections::sync) fn recheck(
    engine: &Engine,
    prepared: &PreparedArchive,
) -> Result<(), ConnectionSyncError> {
    let read = engine.read().or(Err(ConnectionSyncError::Storage))?;
    let current = resolve_onchain_source(&read, prepared.archive.source.id)
        .or(Err(ConnectionSyncError::StaleSource))?;
    if current == prepared.archive.source {
        Ok(())
    } else {
        Err(ConnectionSyncError::StaleSource)
    }
}

pub(super) fn stop_reason(drive: &mut SourceDrive<'_, '_>) -> Option<StopReason> {
    drive
        .execution()
        .time_stop(Instant::now())
        .map(|stop| match stop {
            SyncStop::Cancelled => StopReason::Interrupted,
            SyncStop::Deadline => StopReason::WallTimeCap,
        })
}

#[doc = "The caller's stop behind an early end: cancellation or the deadline; a cap is no caller stop."]
const fn caller_stop(reason: StopReason) -> Option<SyncStop> {
    match reason {
        StopReason::Interrupted => Some(SyncStop::Cancelled),
        StopReason::WallTimeCap => Some(SyncStop::Deadline),
        StopReason::Completed
        | StopReason::GapSatisfied
        | StopReason::ScriptCap
        | StopReason::HistoryCap
        | StopReason::ResponseBytesCap => None,
    }
}

#[doc = "Reports one archive sync: a failure code, or the outcome with its stop."]
#[doc = ""]
#[doc = "Any early end is `Limited`; only a cancellation or the deadline is reported as the caller's stop,"]
#[doc = "and the outcome's own stop reason names a cap."]
pub(super) fn outcome_of<E>(
    result: Result<ChainSyncOutcome, E>,
    failure_code: impl FnOnce(&E) -> ConnectionSyncError,
) -> FamilyDriveOutcome {
    match result {
        Err(error) => outcome_of_failure(failure_code(&error)),
        Ok(outcome) => {
            let stop = outcome.stopped.and_then(caller_stop);
            FamilyDriveOutcome {
                authenticated_peer: None,
                status: if outcome.stopped.is_some() {
                    ConnectionSyncStatus::Limited
                } else {
                    ConnectionSyncStatus::Completed
                },
                family_detail: Some(ConnectionSyncFamilyDetail::Archive { outcome }),
                stop,
                error_code: None,
            }
        }
    }
}

pub(in crate::connections::sync) fn drive(
    engine: &mut Engine,
    prepared: PreparedArchive,
    drive: &mut SourceDrive<'_, '_>,
) -> FamilyDriveOutcome {
    let completed_at = match unix_seconds(drive.invocation()) {
        Ok(seconds) => seconds,
        Err(error) => {
            return outcome_of_failure(error);
        }
    };
    let PreparedArchive {
        connection_id,
        archive,
        client,
        full,
    } = prepared;
    let full_resync = match full_resync_mark(engine, full) {
        Ok(mark) => mark,
        Err(error) => return outcome_of_failure(error),
    };
    match client {
        OnchainClient::Electrum(client) => {
            let spec = ElectrumSyncSpec {
                connection_id,
                network: archive.plan.network,
                members: &archive.plan.members,
                limits: ElectrumSyncLimits {
                    scripts_per_round: SCRIPTS_PER_ROUND,
                    scripts_per_checkpoint: SCRIPTS_PER_CHECKPOINT,
                    max_scripts: MAX_SCRIPTS_PER_SYNC,
                    max_response_bytes: MAX_RESPONSE_BYTES,
                },
                completed_at,
                full_resync,
            };
            let result = sync_electrum(
                &client,
                &mut engine.store,
                &spec,
                |member, start, end| archive.plan.derive(member, start, end),
                || stop_reason(drive),
            );
            outcome_of(result, failure::electrum)
        }
        OnchainClient::Esplora(client) => {
            let spec = EsploraSyncSpec {
                connection_id,
                network: archive.plan.network,
                members: &archive.plan.members,
                limits: EsploraSyncLimits {
                    scripts_per_round: SCRIPTS_PER_ROUND,
                    scripts_per_checkpoint: SCRIPTS_PER_CHECKPOINT,
                    max_scripts: MAX_SCRIPTS_PER_SYNC,
                    max_response_bytes: MAX_RESPONSE_BYTES,
                    in_flight: ESPLORA_IN_FLIGHT,
                },
                completed_at,
                full_resync,
            };
            let result = sync_esplora(
                &client,
                &mut engine.store,
                &spec,
                |member, start, end| archive.plan.derive(member, start, end),
                || stop_reason(drive),
            );
            outcome_of(result, failure::esplora)
        }
        OnchainClient::BitcoinRpc(client) => {
            let spec = BitcoindSyncSpec {
                connection_id,
                plan: &archive.plan,
                limits: BitcoindSyncLimits {
                    max_scripts: MAX_SCRIPTS_PER_SYNC,
                    max_response_bytes: MAX_RESPONSE_BYTES,
                },
                completed_at,
                full_resync,
            };
            let result = sync_bitcoind(&client, &mut engine.store, &spec, || stop_reason(drive));
            outcome_of(result, failure::bitcoind)
        }
    }
}

#[doc = "The root revision a full resync starts at, read just before its first provider request; `None` when the sync resumes."]
pub(super) fn full_resync_mark(
    engine: &Engine,
    full: bool,
) -> Result<Option<clams_ledger::Revision>, ConnectionSyncError> {
    if !full {
        return Ok(None);
    }
    let root = engine
        .store
        .root_info()
        .or(Err(ConnectionSyncError::Storage))?;
    Ok(Some(root.data_revision))
}

pub(super) fn outcome_of_failure(error: ConnectionSyncError) -> FamilyDriveOutcome {
    FamilyDriveOutcome {
        authenticated_peer: None,
        status: ConnectionSyncStatus::Failed,
        family_detail: None,
        stop: None,
        error_code: Some(error),
    }
}
