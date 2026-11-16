#![doc = "Application-managed credential reuse and replacement against one captured connection view."]

use clams_ledger::{ConnectionId, OnchainSourceId, Revision};
use clams_storage_sqlite::api::catalogue::{ConnectionSettings, OnchainSourceSettings};
use clams_storage_sqlite::{ConnectionMaterial, ConnectionMaterialBinding};

use super::super::material::{
    self, CapturedRuntimeMaterials, MaterialOccurrence, RuntimeMaterialRole,
};
use super::super::model::{
    ConnectionMaterialLifecycle, ConnectionSyncError, ConnectionSyncMaterialReference,
    ConnectionSyncRequest,
};
use super::{PreparedSource, preflight::SelectedSource};
use crate::{EngineRead, connections::ConnectionDescriptor};

pub(super) fn capture(
    read: &EngineRead<'_>,
    request: &ConnectionSyncRequest,
    selected: &[SelectedSource],
    occurrences: &[MaterialOccurrence],
) -> Result<CapturedRuntimeMaterials, ConnectionSyncError> {
    let captured = if request.material_lifecycle == ConnectionMaterialLifecycle::RuntimeOnly {
        material::capture(occurrences, &request.material_base)
    } else {
        material::capture_managed(occurrences, &request.material_base)
    };
    let mut captured = captured.map_err(|error| material::map_error(&error))?;
    if request.material_lifecycle == ConnectionMaterialLifecycle::Managed {
        for source in selected {
            let id = source.descriptor.connection.id;
            let saved = read
                .view()
                .connection_material(id)
                .or(Err(ConnectionSyncError::Storage))?;
            if let Some(saved) = saved {
                let reference = reference(request, id);
                let replacement = reference.is_some_and(authentication_supplied);
                let current = binding(read, &source.descriptor)?;
                remember(
                    &mut captured,
                    &saved,
                    &source.descriptor,
                    current.as_ref(),
                    replacement,
                )
                .map_err(|error| material::map_error(&error))?;
            }
        }
    }
    Ok(captured)
}

pub(super) fn records(
    read: &EngineRead<'_>,
    request: &ConnectionSyncRequest,
    sources: &[PreparedSource],
    captured: &CapturedRuntimeMaterials,
) -> Result<Vec<ConnectionMaterial>, ConnectionSyncError> {
    if request.material_lifecycle == ConnectionMaterialLifecycle::RuntimeOnly {
        return Ok(Vec::new());
    }
    let mut records = Vec::new();
    for source in sources {
        if source.descriptor.connection.kind
            == clams_storage_sqlite::api::ConnectionKind::LiquidDescriptor
        {
            continue;
        }
        let Some(binding) = binding(read, &source.descriptor)? else {
            continue;
        };
        let id = binding.connection_id;
        let bytes = |role| captured.bytes(id, role).map(<[u8]>::to_vec);
        let record = ConnectionMaterial {
            binding,
            rune: bytes(RuntimeMaterialRole::CoreLnRune),
            macaroon: bytes(RuntimeMaterialRole::LndMacaroon),
            lnc_pairing: bytes(RuntimeMaterialRole::LncPairing),
            client_secret: bytes(RuntimeMaterialRole::NwcClientSecret),
            password: bytes(RuntimeMaterialRole::PhoenixdPassword),
            ca: super::selection::ca_role(&source.descriptor).and_then(bytes),
            rpc_cookie: bytes(RuntimeMaterialRole::RpcCookie),
            liquid_viewing: bytes(RuntimeMaterialRole::LiquidViewing),
            plugin_secret: None,
        };
        if has_material(&record) {
            records.push(record);
        }
    }
    Ok(records)
}

fn remember(
    captured: &mut CapturedRuntimeMaterials,
    saved: &ConnectionMaterial,
    descriptor: &ConnectionDescriptor,
    current: Option<&ConnectionMaterialBinding>,
    replacement: bool,
) -> Result<(), material::MaterialCaptureError> {
    let id = descriptor.connection.id;
    if !replacement {
        if let Some(bytes) = saved.liquid_viewing.as_deref() {
            captured.remember(id, RuntimeMaterialRole::LiquidViewing, bytes)?;
        }
        for (role, bytes) in [
            (RuntimeMaterialRole::CoreLnRune, saved.rune.as_deref()),
            (RuntimeMaterialRole::LndMacaroon, saved.macaroon.as_deref()),
            (
                RuntimeMaterialRole::LncPairing,
                saved.lnc_pairing.as_deref(),
            ),
            (
                RuntimeMaterialRole::NwcClientSecret,
                saved.client_secret.as_deref(),
            ),
            (
                RuntimeMaterialRole::PhoenixdPassword,
                saved.password.as_deref(),
            ),
        ] {
            if let Some(bytes) = bytes {
                captured.remember(id, role, bytes)?;
            }
        }
        if let Some(role) = super::selection::ca_role(descriptor)
            && let Some(bytes) = saved.ca.as_deref()
        {
            captured.remember(id, role, bytes)?;
        }
    }
    if current.is_some_and(|binding| binding.source == saved.binding.source)
        && let Some(bytes) = saved.rpc_cookie.as_deref()
    {
        captured.remember(id, RuntimeMaterialRole::RpcCookie, bytes)?;
    }
    Ok(())
}

fn binding(
    read: &EngineRead<'_>,
    descriptor: &ConnectionDescriptor,
) -> Result<Option<ConnectionMaterialBinding>, ConnectionSyncError> {
    let Some(configuration) = descriptor.configuration.as_ref() else {
        return Ok(None);
    };
    if configuration.configuration.settings.is_none() {
        return Ok(None);
    }
    Ok(Some(ConnectionMaterialBinding {
        connection_id: descriptor.connection.id,
        generation: descriptor.connection.generation,
        configuration_revision: configuration.revision,
        source: source_binding(read, configuration.configuration.settings.as_ref())?,
    }))
}

fn source_binding(
    read: &EngineRead<'_>,
    settings: Option<&ConnectionSettings>,
) -> Result<Option<(OnchainSourceId, Revision)>, ConnectionSyncError> {
    let source_id = if let Some(ConnectionSettings::Lnd(settings)) = settings {
        settings
            .onchain_source_id
            .filter(|_| settings.profile.includes_native())
    } else {
        super::selection::configured_source_id(settings)?
    };
    let Some(source_id) = source_id else {
        return Ok(None);
    };
    let source = read
        .onchain_source(source_id)
        .or(Err(ConnectionSyncError::Storage))?;
    Ok(source.and_then(|record| {
        matches!(
            record.definition.settings,
            OnchainSourceSettings::BitcoinRpc(_)
        )
        .then_some((source_id, record.revision))
    }))
}

fn reference(
    request: &ConnectionSyncRequest,
    id: ConnectionId,
) -> Option<&ConnectionSyncMaterialReference> {
    request
        .materials
        .iter()
        .find(|reference| reference.connection_id == id)
}

fn authentication_supplied(reference: &ConnectionSyncMaterialReference) -> bool {
    [
        reference.rune_file.as_ref(),
        reference.macaroon_file.as_ref(),
        reference.lnc_pairing_file.as_ref(),
        reference.password_file.as_ref(),
    ]
    .iter()
    .any(Option::is_some)
}

fn has_material(record: &ConnectionMaterial) -> bool {
    [
        record.rune.as_ref(),
        record.macaroon.as_ref(),
        record.lnc_pairing.as_ref(),
        record.client_secret.as_ref(),
        record.password.as_ref(),
        record.ca.as_ref(),
        record.rpc_cookie.as_ref(),
        record.liquid_viewing.as_ref(),
    ]
    .iter()
    .any(Option::is_some)
}

