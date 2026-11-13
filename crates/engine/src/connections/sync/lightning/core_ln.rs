#![doc = "Core Lightning adapter of generic connection sync."]

use super::super::{
    material::{CapturedRuntimeMaterials, RuntimeMaterialRole},
    model::{
        ConnectionSyncAction, ConnectionSyncError, ConnectionSyncRequest,
        SyncCredentialAuthorityError, SyncEvidenceReason,
    },
};
use super::PreparedLightning;
use crate::{
    Engine,
    connections::{ConnectionDescriptor, CoreLnConnectionError, runtime_material},
};

mod driver;
pub(super) use driver::drive_archive;

pub(super) fn prepare(
    engine: &Engine,
    descriptor: &ConnectionDescriptor,
    request: &ConnectionSyncRequest,
    materials: &mut CapturedRuntimeMaterials,
) -> Result<PreparedLightning, ConnectionSyncError> {
    let connection_id = descriptor.connection.id;
    let read = super::prepare::checked_read(engine, descriptor)?;
    let status = read
        .core_ln_sync_status(connection_id)
        .map_err(|error| map_error(&error))?
        .ok_or(ConnectionSyncError::StaleSource)?;
    let rune_bytes = super::prepare::required_material(
        materials,
        connection_id,
        RuntimeMaterialRole::CoreLnRune,
        super::prepare::material_reference(request, connection_id)
            .is_some_and(|reference| reference.rune_file.is_some()),
    )?;
    let rune = runtime_material::decode_core_ln_rune(rune_bytes)
        .or(Err(ConnectionSyncError::InvalidMaterial))?
        .into_string();
    let reference = super::prepare::material_reference(request, connection_id);
    let ca_pem = super::prepare::optional_material(
        materials,
        connection_id,
        RuntimeMaterialRole::CoreLnCa,
        reference.is_some_and(|reference| reference.ca_file.is_some()),
    )?;
    let prepared = crate::connections::core_ln::prepare_core_ln_sync_session_from_read(
        &read,
        connection_id,
        &rune,
        ca_pem,
    )
    .map_err(|error| map_error(&error))?;
    let mut session = prepared
        .into_session(request.tor_proxy.as_ref())
        .map_err(|error| map_error(&error))?;
    if request.action == ConnectionSyncAction::Full {
        session
            .begin_full_resync(engine)
            .map_err(|error| map_error(&error))?;
    }
    Ok(PreparedLightning::CoreLn {
        connection_id,
        session,
        status,
    })
}

pub(in crate::connections::sync) fn map_error(
    error: &CoreLnConnectionError,
) -> ConnectionSyncError {
    match error {
        CoreLnConnectionError::MissingConnection
        | CoreLnConnectionError::WrongConnectionKind
        | CoreLnConnectionError::InactiveConnection
        | CoreLnConnectionError::MissingConfiguration
        | CoreLnConnectionError::InvalidConfiguration
        | CoreLnConnectionError::SourceScopeOwnershipConflict
        | CoreLnConnectionError::UnregisteredAsset(_) => ConnectionSyncError::InvalidConfiguration,
        CoreLnConnectionError::InvalidRune
        | CoreLnConnectionError::InvalidTransportConfiguration => {
            ConnectionSyncError::InvalidMaterial
        }
        CoreLnConnectionError::SyncNotStarted => {
            ConnectionSyncError::InvalidEvidence(SyncEvidenceReason::NotStarted)
        }
        CoreLnConnectionError::StaleSession => ConnectionSyncError::StaleSource,
        CoreLnConnectionError::ResponseTooLarge { request } => {
            ConnectionSyncError::InvalidEvidence(SyncEvidenceReason::ResponseTooLarge { request })
        }
        CoreLnConnectionError::UnreadableResponse { request } => {
            ConnectionSyncError::InvalidEvidence(SyncEvidenceReason::ResponseUnreadable { request })
        }
        CoreLnConnectionError::InvalidResponse => {
            ConnectionSyncError::InvalidEvidence(SyncEvidenceReason::RecordRejected)
        }
        CoreLnConnectionError::Storage(failure) => {
            crate::connections::failure_class::connection_storage_error(failure)
        }
        CoreLnConnectionError::SyncAdmission(_) => ConnectionSyncError::Internal,
        CoreLnConnectionError::Caused { error, source } => {
            rune_authority(error.as_ref(), source.as_ref()).map_or_else(
                || map_error(error),
                ConnectionSyncError::CredentialAuthority,
            )
        }
    }
}

fn rune_authority(
    error: &CoreLnConnectionError,
    source: &(dyn std::error::Error + 'static),
) -> Option<SyncCredentialAuthorityError> {
    if !matches!(error, CoreLnConnectionError::InvalidRune) {
        return None;
    }
    if let Some(clams_cln::ClnRuneError::Authority(authority)) =
        source.downcast_ref::<clams_cln::ClnRuneError>()
    {
        return Some(SyncCredentialAuthorityError::CoreLn(*authority));
    }
    None
}
