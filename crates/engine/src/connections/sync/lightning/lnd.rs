#![doc = "LND adapter of generic connection sync."]

use super::super::{
    material::{CapturedRuntimeMaterials, RuntimeMaterialRole},
    model::{
        ConnectionSyncAction, ConnectionSyncError, ConnectionSyncMaterialReference,
        ConnectionSyncRequest, SyncCredentialAuthorityError, SyncEvidenceReason,
    },
};
use super::PreparedLightning;
use crate::{
    Engine, EngineRead,
    connections::{ConnectionDescriptor, LndConnectionError, LndSyncSession, runtime_material},
};
use clams_ledger::ConnectionId;
use clams_storage_sqlite::api::catalogue::{
    ConnectionSettings, LndConnectionConfiguration, LndTransport,
};

pub(super) fn prepare(
    engine: &Engine,
    descriptor: &ConnectionDescriptor,
    request: &ConnectionSyncRequest,
    materials: &mut CapturedRuntimeMaterials,
) -> Result<PreparedLightning, ConnectionSyncError> {
    let connection_id = descriptor.connection.id;
    let read = super::prepare::checked_read(engine, descriptor)?;
    let status = read
        .lnd_sync_status(connection_id)
        .map_err(|error| map_error(&error))?
        .ok_or(ConnectionSyncError::StaleSource)?;
    let settings = lnd_settings(descriptor)?;
    let reference = super::prepare::material_reference(request, connection_id);
    let incompatible_material = match settings.transport {
        LndTransport::Lnc => reference.is_some_and(|reference| reference.macaroon_file.is_some()),
        LndTransport::Rest | LndTransport::Grpc => {
            reference.is_some_and(|reference| reference.lnc_pairing_file.is_some())
        }
    };
    if incompatible_material {
        return Err(ConnectionSyncError::InvalidMaterial);
    }
    let mut session = match settings.transport {
        LndTransport::Lnc => prepare_lnc_session(&read, connection_id, reference, materials)?,
        LndTransport::Rest | LndTransport::Grpc => {
            prepare_direct_session(&read, connection_id, reference, materials)?
        }
    };
    if request.action == ConnectionSyncAction::Full {
        session
            .begin_full_resync(engine)
            .map_err(|error| map_error(&error))?;
    }
    Ok(PreparedLightning::Lnd {
        connection_id,
        session,
        status,
    })
}

fn lnd_settings(
    descriptor: &ConnectionDescriptor,
) -> Result<&LndConnectionConfiguration, ConnectionSyncError> {
    descriptor
        .configuration
        .as_ref()
        .and_then(|record| record.configuration.settings.as_ref())
        .and_then(|settings| match settings {
            ConnectionSettings::Lnd(settings) => Some(settings),
            ConnectionSettings::Nwc(_)
            | ConnectionSettings::CoreLn(_)
            | ConnectionSettings::Phoenixd(_)
            | ConnectionSettings::LiquidDescriptor(_)
            | ConnectionSettings::BitcoinAddress(_)
            | ConnectionSettings::BitcoinXpub(_)
            | ConnectionSettings::BitcoinDescriptor(_)
            | ConnectionSettings::Plugin => None,
        })
        .ok_or(ConnectionSyncError::InvalidConfiguration)
}

fn prepare_lnc_session(
    read: &EngineRead<'_>,
    connection_id: ConnectionId,
    reference: Option<&ConnectionSyncMaterialReference>,
    materials: &mut CapturedRuntimeMaterials,
) -> Result<LndSyncSession, ConnectionSyncError> {
    let pairing_bytes = super::prepare::required_material(
        materials,
        connection_id,
        RuntimeMaterialRole::LncPairing,
        reference.is_some_and(|reference| reference.lnc_pairing_file.is_some()),
    )?;
    let pairing = runtime_material::decode_lnc_pairing_file(pairing_bytes)
        .or(Err(ConnectionSyncError::InvalidMaterial))?;
    let ca_pem = super::prepare::optional_material(
        materials,
        connection_id,
        RuntimeMaterialRole::LncCa,
        reference.is_some_and(|reference| reference.ca_file.is_some()),
    )?
    .map(<[u8]>::to_vec);
    let prepared = crate::connections::lnd::prepare_lnd_lnc_sync_session_from_read(
        read,
        connection_id,
        pairing,
        ca_pem.as_deref(),
    )
    .map_err(|error| map_error(&error))?;
    prepared.into_session().map_err(|error| map_error(&error))
}

fn prepare_direct_session(
    read: &EngineRead<'_>,
    connection_id: ConnectionId,
    reference: Option<&ConnectionSyncMaterialReference>,
    materials: &mut CapturedRuntimeMaterials,
) -> Result<LndSyncSession, ConnectionSyncError> {
    let macaroon = super::prepare::required_material(
        materials,
        connection_id,
        RuntimeMaterialRole::LndMacaroon,
        reference.is_some_and(|reference| reference.macaroon_file.is_some()),
    )?;
    let ca_pem = super::prepare::optional_material(
        materials,
        connection_id,
        RuntimeMaterialRole::LndCa,
        reference.is_some_and(|reference| reference.ca_file.is_some()),
    )?
    .map(<[u8]>::to_vec);
    let prepared = crate::connections::lnd::prepare_lnd_sync_session_from_read(
        read,
        connection_id,
        macaroon,
        ca_pem.as_deref(),
    )
    .map_err(|error| map_error(&error))?;
    prepared.into_session().map_err(|error| map_error(&error))
}

pub(in crate::connections::sync) fn map_error(error: &LndConnectionError) -> ConnectionSyncError {
    match error {
        LndConnectionError::Selection(_)
        | LndConnectionError::InvalidConfiguration
        | LndConnectionError::TransportChangeAfterEvidence
        | LndConnectionError::InvalidSyncTime
        | LndConnectionError::SourceScopeOwnershipConflict
        | LndConnectionError::UnregisteredAsset(_) => ConnectionSyncError::InvalidConfiguration,
        LndConnectionError::InvalidMacaroon | LndConnectionError::InvalidTransportConfiguration => {
            ConnectionSyncError::InvalidMaterial
        }
        LndConnectionError::StaleSession => ConnectionSyncError::StaleSource,
        LndConnectionError::SyncNotStarted => {
            ConnectionSyncError::InvalidEvidence(SyncEvidenceReason::NotStarted)
        }
        LndConnectionError::ResponseTooLarge { request } => {
            ConnectionSyncError::InvalidEvidence(SyncEvidenceReason::ResponseTooLarge { request })
        }
        LndConnectionError::UnreadableResponse { request } => {
            ConnectionSyncError::InvalidEvidence(SyncEvidenceReason::ResponseUnreadable { request })
        }
        LndConnectionError::LncTransportAuthority => {
            ConnectionSyncError::InvalidEvidence(SyncEvidenceReason::TransportAuthority)
        }
        LndConnectionError::InvalidResponse => {
            ConnectionSyncError::InvalidEvidence(SyncEvidenceReason::RecordRejected)
        }
        LndConnectionError::Storage(failure) => {
            crate::connections::failure_class::connection_storage_error(failure)
        }
        LndConnectionError::NestedRuntime | LndConnectionError::SyncAdmission(_) => {
            ConnectionSyncError::Internal
        }
        LndConnectionError::Caused { error, source } => {
            macaroon_authority(error.as_ref(), source.as_ref()).map_or_else(
                || map_error(error),
                ConnectionSyncError::CredentialAuthority,
            )
        }
    }
}

fn macaroon_authority(
    error: &LndConnectionError,
    source: &(dyn std::error::Error + 'static),
) -> Option<SyncCredentialAuthorityError> {
    if !matches!(error, LndConnectionError::InvalidMacaroon) {
        return None;
    }
    if let Some(clams_lnd::LndMacaroonError::Authority(authority)) =
        source.downcast_ref::<clams_lnd::LndMacaroonError>()
    {
        return Some(SyncCredentialAuthorityError::Lnd(*authority));
    }
    if let Some(clams_lnd::grpc::GrpcError::MacaroonAuthority(authority)) =
        source.downcast_ref::<clams_lnd::grpc::GrpcError>()
    {
        return Some(SyncCredentialAuthorityError::Lnd(*authority));
    }
    None
}

mod driver;
pub(super) use driver::drive_archive;
