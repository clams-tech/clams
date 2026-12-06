#![doc = "Liquid descriptor adapter that syncs into the Liquid archive through its liquid-chain onchain source."]

use super::{
    super::{
        material::CapturedRuntimeMaterials,
        model::{ConnectionSyncAction, ConnectionSyncError, ConnectionSyncRequest},
        prepare::SourceDrive,
        run::FamilyDriveOutcome,
    },
    archive::{failure, full_resync_mark, outcome_of, outcome_of_failure, stop_reason},
    open_source_client, unix_seconds,
};

const LIQUID_ELECTRUM: &str = "Liquid Electrum server";
#[doc = "Largest response body a Liquid sync accepts."]
const MAX_RESPONSE_BYTES: usize = MAX_RESPONSE_BODY_BYTES;
#[doc = "Largest decoded Liquid block header."]
const MAX_HEADER_BYTES: usize = 4 * 1024;
const LIQUID_ESPLORA: &str = "Liquid Esplora server";
use crate::{
    Engine, EngineRead,
    connections::{
        ConnectionDescriptor,
        failure_class::connection_storage_error,
        liquid_sync::{
            LiquidScript, LiquidSyncError, LiquidSyncLimits, LiquidSyncSpec, sync_liquid,
            sync_liquid_esplora,
        },
        onchain_source::{OnchainClient, ResolvedOnchainSource, resolve_onchain_source},
    },
};
use clams_ledger::{ConnectionId, OnchainSourceId};
use clams_storage_sqlite::api::catalogue::{
    ConnectionSettings, LiquidDescriptorConnectionConfiguration, MAX_RESPONSE_BODY_BYTES,
    OnchainChain,
};
use clams_storage_sqlite::api::{ConnectionKind, StorageError};

#[doc = "A Liquid descriptor connection that syncs into the Liquid archive through its liquid-chain onchain source."]
pub(in crate::connections::sync) struct PreparedLiquid {
    connection_id: ConnectionId,
    settings: LiquidDescriptorConnectionConfiguration,
    pub(in crate::connections::sync) source: ResolvedOnchainSource,
    client: OnchainClient,
    scripts: Vec<LiquidScript>,
    full: bool,
    viewing: Vec<clams_liquid_wallet::Slip77Descriptor>,
}

fn settings(
    descriptor: &ConnectionDescriptor,
) -> Result<&LiquidDescriptorConnectionConfiguration, ConnectionSyncError> {
    if descriptor.connection.kind != ConnectionKind::LiquidDescriptor {
        return Err(ConnectionSyncError::InvalidConfiguration);
    }
    match descriptor
        .configuration
        .as_ref()
        .and_then(|record| record.configuration.settings.as_ref())
    {
        Some(ConnectionSettings::LiquidDescriptor(settings)) => Ok(settings),
        Some(_) | None => Err(ConnectionSyncError::InvalidConfiguration),
    }
}

#[doc = "The liquid-chain onchain source the settings name."]
fn liquid_source(
    read: &EngineRead<'_>,
    settings: &LiquidDescriptorConnectionConfiguration,
) -> Result<ResolvedOnchainSource, ConnectionSyncError> {
    let source = match resolve_onchain_source(read, settings.source_id) {
        Ok(source) => source,
        Err(StorageError::MissingDependency(_)) => {
            return Err(ConnectionSyncError::InvalidConfiguration);
        }
        Err(error) => return Err(connection_storage_error(&error.into())),
    };
    source
        .require_chain(OnchainChain::Liquid)
        .or(Err(ConnectionSyncError::InvalidConfiguration))?;
    Ok(source)
}

pub(in crate::connections::sync) fn preflight(
    read: &EngineRead<'_>,
    descriptor: &ConnectionDescriptor,
) -> Result<(), ConnectionSyncError> {
    liquid_source(read, settings(descriptor)?).map(drop)
}

pub(in crate::connections::sync) fn prepare(
    engine: &Engine,
    descriptor: &ConnectionDescriptor,
    sync_request: &ConnectionSyncRequest,
    materials: &mut CapturedRuntimeMaterials,
) -> Result<PreparedLiquid, ConnectionSyncError> {
    let settings = settings(descriptor)?.clone();
    let bytes = materials
        .bytes(
            descriptor.connection.id,
            super::super::material::RuntimeMaterialRole::LiquidViewing,
        )
        .ok_or(ConnectionSyncError::InvalidRequest(
            super::super::model::SyncRequestReason::LiquidViewingMissing,
        ))?;
    let viewing = crate::connections::liquid_descriptor::viewing_members(&settings, bytes)
        .or(Err(ConnectionSyncError::InvalidMaterial))?;
    let scripts = if settings.members.iter().any(|member| {
        matches!(
            member.policy,
            clams_storage_sqlite::api::catalogue::WalletDiscoveryPolicy::GapLimited { .. }
        )
    }) {
        Vec::new()
    } else {
        settings
            .derived_scripts()
            .or(Err(ConnectionSyncError::InvalidConfiguration))?
            .into_iter()
            .map(|derived| LiquidScript {
                member: derived.member,
                index: derived.index,
                script: derived.script.into_bytes(),
            })
            .collect()
    };
    let source = liquid_source(
        &engine.read().or(Err(ConnectionSyncError::Storage))?,
        &settings,
    )?;
    let client = open_source_client(
        &source,
        MAX_RESPONSE_BYTES,
        materials,
        descriptor.connection.id,
        sync_request.tor_proxy.as_ref(),
    )?;
    Ok(PreparedLiquid {
        connection_id: descriptor.connection.id,
        settings,
        source,
        client,
        scripts,
        full: sync_request.action == ConnectionSyncAction::Full,
        viewing,
    })
}

pub(in crate::connections::sync) fn recheck(
    engine: &Engine,
    prepared: &PreparedLiquid,
) -> Result<(), ConnectionSyncError> {
    let read = engine.read().or(Err(ConnectionSyncError::Storage))?;
    let descriptor = read
        .connection_descriptor(prepared.connection_id)
        .or(Err(ConnectionSyncError::Storage))?
        .ok_or(ConnectionSyncError::StaleSource)?;
    let current = settings(&descriptor)?;
    if *current != prepared.settings || liquid_source(&read, current)? != prepared.source {
        return Err(ConnectionSyncError::StaleSource);
    }
    Ok(())
}

fn failure_code(source_id: OnchainSourceId, error: &LiquidSyncError) -> ConnectionSyncError {
    match error {
        LiquidSyncError::Transport(clams_electrum::Error::CertificateRejected) => {
            failure::certificate(LIQUID_ELECTRUM)
        }
        LiquidSyncError::Transport(_) => failure::unreachable(LIQUID_ELECTRUM),
        LiquidSyncError::EsploraTransport(clams_esplora::Error::CertificateRejected) => {
            failure::certificate(LIQUID_ESPLORA)
        }
        LiquidSyncError::EsploraTransport(_) => failure::unreachable(LIQUID_ESPLORA),
        LiquidSyncError::Status { status } => failure::http_status(LIQUID_ESPLORA, *status),
        LiquidSyncError::Rejected => failure::rejected(LIQUID_ELECTRUM),
        LiquidSyncError::EsploraDecode(_) => failure::unreadable(LIQUID_ESPLORA),
        LiquidSyncError::Decode(_)
        | LiquidSyncError::Header(_)
        | LiquidSyncError::ResponseCount { .. }
        | LiquidSyncError::Hex(_)
        | LiquidSyncError::Json(_)
        | LiquidSyncError::Transaction(_)
        | LiquidSyncError::OutOfRange(_) => failure::unreadable(LIQUID_ELECTRUM),
        LiquidSyncError::LimitExceeded {
            resource, limit, ..
        } => failure::limit(resource, *limit),
        LiquidSyncError::Storage(_) => ConnectionSyncError::Storage,
        LiquidSyncError::UnknownPolicyAsset => ConnectionSyncError::InvalidRequest(
            super::super::model::SyncRequestReason::LiquidPolicyAssetUnknown,
        ),
        LiquidSyncError::NetworkMismatch { stored, served } => ConnectionSyncError::InvalidRequest(
            super::super::model::SyncRequestReason::LiquidNetworkMismatch {
                source_id,
                served: *served,
                stored: *stored,
            },
        ),
        LiquidSyncError::Opening(_) => ConnectionSyncError::InvalidMaterial,
    }
}

#[doc = "The stored genesis, and a fresh identity for the L-BTC a first sync registers."]
fn first_sync_inputs(
    engine: &Engine,
    connection_id: ConnectionId,
) -> Result<(Option<elements::BlockHash>, clams_ledger::AssetId), ConnectionSyncError> {
    let genesis = engine
        .read()
        .and_then(|read| read.view().liquid_genesis(connection_id))
        .or(Err(ConnectionSyncError::Storage))?;
    let liquid_bitcoin = clams_ledger::AssetId::try_from_bytes(uuid::Uuid::new_v4().into_bytes())
        .or(Err(ConnectionSyncError::Internal))?;
    Ok((genesis, liquid_bitcoin))
}

pub(in crate::connections::sync) fn drive(
    engine: &mut Engine,
    prepared: PreparedLiquid,
    drive: &mut SourceDrive<'_, '_>,
) -> FamilyDriveOutcome {
    let completed_at = match unix_seconds(drive.invocation()) {
        Ok(seconds) => seconds,
        Err(error) => return outcome_of_failure(error),
    };
    let PreparedLiquid {
        connection_id,
        settings,
        source,
        client,
        scripts,
        full,
        viewing,
    } = prepared;
    let full_resync = match full_resync_mark(engine, full) {
        Ok(mark) => mark,
        Err(error) => return outcome_of_failure(error),
    };
    let (genesis, liquid_bitcoin) = match first_sync_inputs(engine, connection_id) {
        Ok(inputs) => inputs,
        Err(error) => return outcome_of_failure(error),
    };
    let spec = LiquidSyncSpec {
        connection_id,
        genesis,
        settings: &settings,
        liquid_bitcoin,
        scripts: &scripts,
        viewing: &viewing,
        limits: LiquidSyncLimits {
            max_response_bytes: MAX_RESPONSE_BYTES,
            max_header_bytes: MAX_HEADER_BYTES,
        },
        completed_at,
        full_resync,
    };
    let result = match &client {
        OnchainClient::Electrum(client) => {
            sync_liquid(client, &mut engine.store, &spec, || stop_reason(drive))
        }
        OnchainClient::Esplora(client) => {
            sync_liquid_esplora(client, &mut engine.store, &spec, || stop_reason(drive))
        }
        OnchainClient::BitcoinRpc(_) => {
            return outcome_of_failure(ConnectionSyncError::InvalidConfiguration);
        }
    };
    outcome_of(result, |error| failure_code(source.id, error))
}
