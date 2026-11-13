#![doc = "Native provider preparation and plans for generic connection sync."]

use super::{
    material::CapturedRuntimeMaterials,
    model::{ConnectionSyncError, SyncEvidenceReason},
    onchain::{NATIVE_FILL_RESPONSE_BYTES, open_native_client},
    prepare::SourceDrive,
};
use crate::connections::failure_class::connection_storage_error;
use crate::{
    Engine,
    connections::{
        lnd::chain_fill::{LndChainFill, fill},
        onchain_source::{OnchainClient, ResolvedOnchainSource, resolve_onchain_source},
    },
};
use clams_ledger::ConnectionId;
use clams_storage_sqlite::api::StorageError;

pub(super) struct Provider {
    pub(super) source: ResolvedOnchainSource,
    client: OnchainClient,
    network: bitcoin::Network,
}

pub(super) enum PreparedNative {
    NotApplicable,
    Provider(Box<Provider>),
}

pub(super) enum NativePlan {
    NotApplicable,
    Provider {
        source: ResolvedOnchainSource,
        network: bitcoin::Network,
    },
}

fn plan(engine: &Engine, connection_id: ConnectionId) -> Result<NativePlan, ConnectionSyncError> {
    let read = engine.read().or(Err(ConnectionSyncError::Storage))?;
    let state = crate::connections::lnd::validated_lnd_state(&read, connection_id)
        .or(Err(ConnectionSyncError::InvalidConfiguration))?;
    let Some(source_id) = state.settings.onchain_source_id else {
        return Ok(NativePlan::NotApplicable);
    };
    if !state.settings.profile.includes_native() {
        return Ok(NativePlan::NotApplicable);
    }
    match resolve_onchain_source(&read, source_id) {
        Ok(source) => Ok(NativePlan::Provider {
            source,
            network: state.settings.network,
        }),
        Err(StorageError::MissingDependency(_)) => Err(ConnectionSyncError::InvalidConfiguration),
        Err(error) => Err(connection_storage_error(&error.into())),
    }
}

#[doc = "Whether the connection is an LND node with a chain source to fill from, and that source."]
pub(super) fn preflight(
    engine: &Engine,
    connection_id: ConnectionId,
    is_lnd: bool,
) -> Result<NativePlan, ConnectionSyncError> {
    if is_lnd {
        plan(engine, connection_id)
    } else {
        Ok(NativePlan::NotApplicable)
    }
}

pub(super) fn prepare(
    plan: NativePlan,
    materials: &mut CapturedRuntimeMaterials,
    connection_id: ConnectionId,
    proxy: Option<&clams_source::proxy::TorProxy>,
) -> Result<PreparedNative, ConnectionSyncError> {
    Ok(match plan {
        NativePlan::NotApplicable => PreparedNative::NotApplicable,
        NativePlan::Provider { source, network } => {
            let client = open_native_client(&source, materials, connection_id, proxy)?;
            PreparedNative::Provider(Box::new(Provider {
                source,
                client,
                network,
            }))
        }
    })
}

pub(super) fn recheck(
    engine: &Engine,
    connection_id: ConnectionId,
    prepared: &PreparedNative,
) -> Result<(), ConnectionSyncError> {
    let PreparedNative::Provider(provider) = prepared else {
        return Ok(());
    };
    match plan(engine, connection_id) {
        Ok(NativePlan::Provider { source, .. }) if source == provider.source => Ok(()),
        Ok(NativePlan::Provider { .. } | NativePlan::NotApplicable)
        | Err(ConnectionSyncError::InvalidConfiguration) => Err(ConnectionSyncError::StaleSource),
        Err(error) => Err(error),
    }
}

pub(super) struct NativeDriveOutcome {
    pub(super) fill: Option<LndChainFill>,
    pub(super) error_code: Option<ConnectionSyncError>,
}

#[doc = "Fetches the transactions the node's channel rows name from the connection's chain source."]
pub(super) fn drive(
    engine: &mut Engine,
    prepared: PreparedNative,
    drive: &SourceDrive<'_, '_>,
) -> NativeDriveOutcome {
    let PreparedNative::Provider(provider) = prepared else {
        return NativeDriveOutcome {
            fill: None,
            error_code: None,
        };
    };
    match fill(
        engine,
        drive.connection_id(),
        provider.network,
        &provider.client,
        NATIVE_FILL_RESPONSE_BYTES,
    ) {
        Ok(receipt) => NativeDriveOutcome {
            fill: Some(receipt),
            error_code: None,
        },
        Err(error) => NativeDriveOutcome {
            fill: None,
            error_code: Some(failure_code(&error)),
        },
    }
}

fn failure_code(
    error: &crate::connections::lnd::chain_fill::ChainFillError,
) -> ConnectionSyncError {
    use crate::connections::lnd::chain_fill::ChainFillError as Error;
    match error {
        Error::Storage(_) => ConnectionSyncError::Storage,
        Error::Channel(_) => {
            ConnectionSyncError::InvalidEvidence(SyncEvidenceReason::ChannelFunding)
        }
        Error::Electrum(_) | Error::Esplora(_) | Error::Bitcoind(_) => {
            ConnectionSyncError::OnchainSourceFailure
        }
    }
}
