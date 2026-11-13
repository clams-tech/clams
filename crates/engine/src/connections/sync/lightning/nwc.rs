#![doc = "NWC adapter of generic connection sync."]

use super::super::{
    material::{CapturedRuntimeMaterials, RuntimeMaterialRole},
    model::{
        ConnectionSyncAction, ConnectionSyncError, ConnectionSyncRequest, SyncEvidenceReason,
        SyncProviderReason,
    },
};
use super::PreparedLightning;
use crate::{
    Engine,
    connections::{ConnectionDescriptor, NwcConnectionError, runtime_material},
};

mod drive;
pub(super) use drive::drive;

pub(super) fn prepare(
    engine: &Engine,
    descriptor: &ConnectionDescriptor,
    request: &ConnectionSyncRequest,
    materials: &mut CapturedRuntimeMaterials,
) -> Result<PreparedLightning, ConnectionSyncError> {
    let connection_id = descriptor.connection.id;
    let read = super::prepare::checked_read(engine, descriptor)?;
    let status = read
        .nwc_sync_status(connection_id)
        .map_err(|error| map_error(&error))?
        .ok_or(ConnectionSyncError::StaleSource)?;
    let reference = super::prepare::material_reference(request, connection_id);
    let secret_bytes = super::prepare::required_material(
        materials,
        connection_id,
        RuntimeMaterialRole::NwcClientSecret,
        false,
    )?;
    let secret = runtime_material::decode_nwc_client_secret(secret_bytes)
        .or(Err(ConnectionSyncError::InvalidMaterial))?
        .into_string();
    let additional_root = super::prepare::optional_material(
        materials,
        connection_id,
        RuntimeMaterialRole::NwcAdditionalRoot,
        reference.is_some_and(|reference| reference.ca_file.is_some()),
    )?;
    let prepared = read
        .prepare_nwc_sync_access(connection_id, &secret, additional_root)
        .map_err(|error| map_error(&error))?;
    drop(read);
    let mut session = engine
        .nwc_sync_session_from_access(prepared, request.tor_proxy.as_ref())
        .map_err(|error| map_error(&error))?;
    if request.action == ConnectionSyncAction::Full {
        session
            .begin_full_resync(engine)
            .map_err(|error| map_error(&error))?;
    }
    Ok(PreparedLightning::Nwc {
        connection_id,
        session,
        status,
    })
}

pub(in crate::connections::sync) const fn map_error(
    error: &NwcConnectionError,
) -> ConnectionSyncError {
    match error {
        NwcConnectionError::MissingConnection
        | NwcConnectionError::WrongConnectionKind
        | NwcConnectionError::InactiveConnection
        | NwcConnectionError::MissingConfiguration
        | NwcConnectionError::InvalidConfiguration
        | NwcConnectionError::Pairing(_)
        | NwcConnectionError::InvalidSyncTime
        | NwcConnectionError::SourceScopeOwnershipConflict
        | NwcConnectionError::UnregisteredAsset(_) => ConnectionSyncError::InvalidConfiguration,
        NwcConnectionError::InvalidCredential
        | NwcConnectionError::Credential(_)
        | NwcConnectionError::InvalidTransportConfiguration => ConnectionSyncError::InvalidMaterial,
        NwcConnectionError::StaleSession => ConnectionSyncError::StaleSource,
        NwcConnectionError::InvalidResponse => {
            ConnectionSyncError::InvalidEvidence(SyncEvidenceReason::ResponseUnreadable {
                request: "nwc",
            })
        }
        NwcConnectionError::RelayConnect(kind) => {
            ConnectionSyncError::ProviderFailure(Some(SyncProviderReason::NwcRelayConnect(*kind)))
        }
        NwcConnectionError::RelayCall(kind) => {
            ConnectionSyncError::ProviderFailure(Some(SyncProviderReason::NwcRelayCall(*kind)))
        }
        NwcConnectionError::Storage(_) => ConnectionSyncError::Storage,
        NwcConnectionError::Runtime(_)
        | NwcConnectionError::NestedRuntime
        | NwcConnectionError::SyncAdmission(_) => ConnectionSyncError::Internal,
        NwcConnectionError::Caused { error, .. } => map_error(error),
    }
}

