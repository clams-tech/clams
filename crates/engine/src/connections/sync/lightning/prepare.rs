#![doc = "Shared preparation for Lightning-family sync: checked reads and saved credentials."]

use super::super::{
    material::{CapturedRuntimeMaterials, RuntimeMaterialRole},
    model::{ConnectionSyncError, ConnectionSyncRequest},
};
use super::{PreparedLightning, core_ln, lnd, nwc, phoenixd};
use crate::{Engine, EngineRead, connections::ConnectionDescriptor};
use clams_storage_sqlite::api::ConnectionKind;

pub(super) fn prepare(
    engine: &Engine,
    descriptor: &ConnectionDescriptor,
    request: &ConnectionSyncRequest,
    materials: &mut CapturedRuntimeMaterials,
) -> Result<PreparedLightning, ConnectionSyncError> {
    match descriptor.connection.kind {
        ConnectionKind::CoreLn => core_ln::prepare(engine, descriptor, request, materials),
        ConnectionKind::Lnd => lnd::prepare(engine, descriptor, request, materials),
        ConnectionKind::Nwc => nwc::prepare(engine, descriptor, request, materials),
        ConnectionKind::Phoenixd => phoenixd::prepare(engine, descriptor, request, materials),
        ConnectionKind::Address
        | ConnectionKind::XPub
        | ConnectionKind::Descriptor
        | ConnectionKind::LiquidDescriptor
        | ConnectionKind::Phoenix
        | ConnectionKind::Custom
        | ConnectionKind::River
        | ConnectionKind::Plugin
        | _ => Err(ConnectionSyncError::InvalidRequest(
            crate::connections::SyncRequestReason::UnsupportedKind,
        )),
    }
}

pub(super) fn checked_read<'a>(
    engine: &'a Engine,
    descriptor: &ConnectionDescriptor,
) -> Result<EngineRead<'a>, ConnectionSyncError> {
    let read = engine.read().or(Err(ConnectionSyncError::Storage))?;
    let current = read
        .connection_descriptor(descriptor.connection.id)
        .or(Err(ConnectionSyncError::Storage))?;
    if current.as_ref() != Some(descriptor) {
        return Err(ConnectionSyncError::StaleSource);
    }
    Ok(read)
}

#[doc = "The saved credential `role` of `connection_id`, or `RuntimeAccessRequired` when none is saved."]
pub(super) fn required_material(
    materials: &CapturedRuntimeMaterials,
    connection_id: clams_ledger::ConnectionId,
    role: RuntimeMaterialRole,
) -> Result<&[u8], ConnectionSyncError> {
    materials
        .bytes(connection_id, role)
        .ok_or(ConnectionSyncError::RuntimeAccessRequired)
}

#[doc = "The saved credential `role` of `connection_id` decoded by `decode`: `RuntimeAccessRequired`"]
#[doc = "when none is saved, `InvalidMaterial` when it does not decode."]
pub(super) fn decoded_material<T, E>(
    materials: &CapturedRuntimeMaterials,
    connection_id: clams_ledger::ConnectionId,
    role: RuntimeMaterialRole,
    decode: impl FnOnce(&[u8]) -> Result<T, E>,
) -> Result<T, ConnectionSyncError> {
    decode(required_material(materials, connection_id, role)?)
        .or(Err(ConnectionSyncError::InvalidMaterial))
}

pub(super) fn recheck(
    engine: &Engine,
    prepared: &PreparedLightning,
) -> Result<(), ConnectionSyncError> {
    let read = engine.read().or(Err(ConnectionSyncError::Storage))?;
    match prepared {
        PreparedLightning::CoreLn {
            connection_id,
            status,
            ..
        } => ensure_status(
            read.core_ln_sync_status(*connection_id)
                .map_err(|error| core_ln::map_error(&error))?
                .as_ref(),
            status,
        ),
        PreparedLightning::Lnd {
            connection_id,
            status,
            ..
        } => ensure_status(
            read.lnd_sync_status(*connection_id)
                .map_err(|error| lnd::map_error(&error))?
                .as_ref(),
            status,
        ),
        PreparedLightning::Nwc {
            connection_id,
            status,
            ..
        } => ensure_status(
            read.nwc_sync_status(*connection_id)
                .map_err(|error| nwc::map_error(&error))?
                .as_ref(),
            status,
        ),
        PreparedLightning::Phoenixd {
            connection_id,
            status,
            ..
        } => ensure_status(
            read.phoenixd_sync_status(*connection_id)
                .map_err(|error| phoenixd::map_error(&error))?
                .as_ref(),
            status,
        ),
    }
}

fn ensure_status<T: PartialEq>(
    actual: Option<&T>,
    expected: &T,
) -> Result<(), ConnectionSyncError> {
    if actual == Some(expected) {
        Ok(())
    } else {
        Err(ConnectionSyncError::StaleSource)
    }
}
