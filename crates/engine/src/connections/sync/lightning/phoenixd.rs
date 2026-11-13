#![doc = "Phoenixd adapter of generic connection sync."]

use super::super::{
    material::{CapturedRuntimeMaterials, RuntimeMaterialRole},
    model::{ConnectionSyncAction, ConnectionSyncError, ConnectionSyncRequest, SyncEvidenceReason},
};
use super::PreparedLightning;
use crate::{
    Engine,
    connections::{
        ConnectionDescriptor, PhoenixdConnectionError, PhoenixdRuntimeAccess, PhoenixdSyncSession,
        runtime_material,
    },
};
use clams_ledger::ConnectionId;

mod driver;
pub(super) use driver::drive;

pub(super) fn prepare(
    engine: &Engine,
    descriptor: &ConnectionDescriptor,
    request: &ConnectionSyncRequest,
    materials: &mut CapturedRuntimeMaterials,
) -> Result<PreparedLightning, ConnectionSyncError> {
    let connection_id = descriptor.connection.id;
    let read = super::prepare::checked_read(engine, descriptor)?;
    let status = read
        .phoenixd_sync_status(connection_id)
        .map_err(|error| map_error(&error))?
        .ok_or(ConnectionSyncError::StaleSource)?;
    drop(read);

    let mut session = engine
        .phoenixd_sync_session(connection_id)
        .map_err(|error| map_error(&error))?;
    if request.action == ConnectionSyncAction::Full {
        session
            .begin_full_resync(engine)
            .map_err(|error| map_error(&error))?;
    }
    let verified_read = super::prepare::checked_read(engine, descriptor)?;
    let verified_status = verified_read
        .phoenixd_sync_status(connection_id)
        .map_err(|error| map_error(&error))?
        .ok_or(ConnectionSyncError::StaleSource)?;
    if verified_status != status {
        return Err(ConnectionSyncError::StaleSource);
    }
    let access = runtime_access(&session, request, connection_id, materials)?;
    drop(verified_read);
    if access.is_none() {
        return Err(ConnectionSyncError::RuntimeAccessRequired);
    }

    Ok(PreparedLightning::Phoenixd {
        connection_id,
        session,
        access,
        status,
    })
}

fn runtime_access(
    session: &PhoenixdSyncSession,
    request: &ConnectionSyncRequest,
    connection_id: ConnectionId,
    materials: &mut CapturedRuntimeMaterials,
) -> Result<Option<PhoenixdRuntimeAccess>, ConnectionSyncError> {
    let reference = super::prepare::material_reference(request, connection_id);
    let password_bytes = super::prepare::optional_material(
        materials,
        connection_id,
        RuntimeMaterialRole::PhoenixdPassword,
        reference.is_some_and(|reference| reference.password_file.is_some()),
    )?;
    let ca_pem = super::prepare::optional_material(
        materials,
        connection_id,
        RuntimeMaterialRole::PhoenixdCa,
        reference.is_some_and(|reference| reference.ca_file.is_some()),
    )?;
    if password_bytes.is_none() && ca_pem.is_some() {
        return Err(ConnectionSyncError::InvalidMaterial);
    }
    let Some(password_bytes) = password_bytes else {
        return Ok(None);
    };
    let password = runtime_material::decode_phoenixd_password(password_bytes)
        .or(Err(ConnectionSyncError::InvalidMaterial))?
        .into_string();
    let prepared = crate::connections::phoenixd::PreparedPhoenixdRuntimeAccess::prepare(
        session, &password, ca_pem,
    )
    .map_err(|error| map_error(&error))?;
    Ok(Some(
        prepared
            .into_runtime_access(request.tor_proxy.as_ref())
            .map_err(|error| map_error(&error))?,
    ))
}

pub(in crate::connections::sync) const fn map_error(
    error: &PhoenixdConnectionError,
) -> ConnectionSyncError {
    match error {
        PhoenixdConnectionError::MissingConnection
        | PhoenixdConnectionError::WrongConnectionKind
        | PhoenixdConnectionError::InactiveConnection
        | PhoenixdConnectionError::MissingConfiguration
        | PhoenixdConnectionError::InvalidConfiguration
        | PhoenixdConnectionError::SourceScopeOwnershipConflict
        | PhoenixdConnectionError::ConnectionUsesCsvImport
        | PhoenixdConnectionError::UnregisteredAsset(_) => {
            ConnectionSyncError::InvalidConfiguration
        }
        PhoenixdConnectionError::InvalidCredential
        | PhoenixdConnectionError::InvalidTransportConfiguration => {
            ConnectionSyncError::InvalidMaterial
        }
        PhoenixdConnectionError::StaleSession => ConnectionSyncError::StaleSource,
        PhoenixdConnectionError::InvalidResponse => {
            ConnectionSyncError::InvalidEvidence(SyncEvidenceReason::ResponseUnreadable {
                request: "phoenixd",
            })
        }
        PhoenixdConnectionError::ProviderFailure => ConnectionSyncError::ProviderFailure(None),
        PhoenixdConnectionError::Storage(_) => ConnectionSyncError::Storage,
        PhoenixdConnectionError::SyncAdmission(_) => ConnectionSyncError::Internal,
        PhoenixdConnectionError::Caused { error, .. } => map_error(error),
    }
}
