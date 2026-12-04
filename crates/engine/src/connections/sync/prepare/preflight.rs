#![doc = "Preflight plan of a sync invocation and its selected sources."]

use super::selection;
use crate::{Engine, EngineRead};
use clams_ledger::ConnectionId;
use clams_storage_sqlite::api::ConnectionKind;
use std::collections::BTreeSet;

use super::super::{
    material::{MaterialOccurrence, RuntimeMaterialRole},
    model::{ConnectionSyncError, ConnectionSyncRequest},
};

pub(super) struct Plan {
    pub(super) selected: Vec<SelectedSource>,
    pub(super) occurrences: Vec<MaterialOccurrence>,
}

pub(super) struct SelectedSource {
    pub(super) descriptor: crate::connections::ConnectionDescriptor,
    pub(super) archive: Option<crate::connections::chain_sync::ArchivePlan>,
    pub(super) native: super::super::native::NativePlan,
}

#[derive(Default)]
struct MaterialOccurrences {
    values: Vec<MaterialOccurrence>,
    roles: BTreeSet<(ConnectionId, RuntimeMaterialRole)>,
}

pub(super) fn plan(
    engine: &Engine,
    read: &EngineRead<'_>,
    request: &ConnectionSyncRequest,
    descriptors: Vec<crate::connections::ConnectionDescriptor>,
) -> Result<Plan, ConnectionSyncError> {
    validate_request(request)?;
    let mut materials = MaterialOccurrences::default();
    let mut selected = Vec::with_capacity(descriptors.len());
    for descriptor in descriptors {
        selected.push(preflight_source(engine, read, descriptor, &mut materials)?);
    }
    Ok(Plan {
        selected,
        occurrences: materials.values,
    })
}

fn validate_request(request: &ConnectionSyncRequest) -> Result<(), ConnectionSyncError> {
    if u64::try_from(request.invocation.observed_at.seconds()).is_err() {
        return Err(ConnectionSyncError::InvalidRequest(
            crate::connections::SyncRequestReason::InvocationTime,
        ));
    }
    if !request.material_base.is_absolute() {
        return Err(ConnectionSyncError::InvalidMaterial);
    }
    Ok(())
}

fn preflight_source(
    engine: &Engine,
    read: &EngineRead<'_>,
    descriptor: crate::connections::ConnectionDescriptor,
    materials: &mut MaterialOccurrences,
) -> Result<SelectedSource, ConnectionSyncError> {
    let configured = descriptor
        .configuration
        .as_ref()
        .and_then(|record| record.configuration.settings.as_ref());
    let archive = if configured.is_some() {
        preflight_family(read, &descriptor)?
    } else {
        None
    };
    let native = preflight_native(engine, &descriptor)?;
    if let super::super::native::NativePlan::Provider { source, .. } = &native {
        selection::add_cookie_occurrence(
            descriptor.connection.id,
            source,
            &mut materials.roles,
            &mut materials.values,
        );
    }
    if let Some(source_id) = selection::configured_source_id(configured) {
        let source = crate::connections::onchain_source::resolve_onchain_source(read, source_id)
            .or(Err(ConnectionSyncError::InvalidConfiguration))?;
        selection::add_cookie_occurrence(
            descriptor.connection.id,
            &source,
            &mut materials.roles,
            &mut materials.values,
        );
    }
    Ok(SelectedSource {
        descriptor,
        archive,
        native,
    })
}

#[doc = "Validates the connection's family settings and returns its chain-archive plan when it has one."]
fn preflight_family(
    read: &EngineRead<'_>,
    descriptor: &crate::connections::ConnectionDescriptor,
) -> Result<Option<crate::connections::chain_sync::ArchivePlan>, ConnectionSyncError> {
    if let Some(archive) = super::super::onchain::archive::plan(read, descriptor)? {
        return Ok(Some(archive));
    }
    match descriptor.connection.kind {
        ConnectionKind::LiquidDescriptor => {
            super::super::onchain::liquid::preflight(read, descriptor).map(|()| None)
        }
        ConnectionKind::Address
        | ConnectionKind::XPub
        | ConnectionKind::Descriptor
        | ConnectionKind::CoreLn
        | ConnectionKind::Lnd
        | ConnectionKind::Nwc
        | ConnectionKind::Phoenixd
        | ConnectionKind::Phoenix
        | ConnectionKind::Custom
        | ConnectionKind::River
        | ConnectionKind::Plugin
        | _ => Ok(None),
    }
}

fn preflight_native(
    engine: &Engine,
    descriptor: &crate::connections::ConnectionDescriptor,
) -> Result<super::super::native::NativePlan, ConnectionSyncError> {
    let configured = descriptor
        .configuration
        .as_ref()
        .and_then(|record| record.configuration.settings.as_ref())
        .is_some();
    if configured {
        super::super::native::preflight(
            engine,
            descriptor.connection.id,
            descriptor.connection.kind == ConnectionKind::Lnd,
        )
    } else {
        Ok(super::super::native::NativePlan::NotApplicable)
    }
}
