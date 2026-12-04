#![doc = "Prepares a generic sync invocation: preflight, source selection and per-source drive."]

mod managed;
mod preflight;
mod selection;
mod source_drive;

use super::{
    material,
    model::{
        ConnectionSyncAction, ConnectionSyncError, ConnectionSyncRequest, ConnectionSyncSelection,
    },
};
use crate::{Engine, EngineRead, connections::ConnectionDescriptor};
use clams_storage_sqlite::api::{ConnectionKind, ConnectionState};

pub(super) struct Prepared {
    pub(super) sources: Vec<PreparedSource>,
    pub(super) materials: Vec<clams_storage_sqlite::ConnectionMaterial>,
}

pub(super) struct PreparedSource {
    pub(super) descriptor: ConnectionDescriptor,
    pub(super) family: PreparedFamily,
    pub(super) native: super::native::PreparedNative,
}

pub(super) enum PreparedFamily {
    ImportRequired,
    Unconfigured,
    Archive(Box<super::onchain::archive::PreparedArchive>),
    Liquid(Box<super::onchain::liquid::PreparedLiquid>),
    Lightning(Box<super::lightning::PreparedLightning>),
    Plugin(Box<super::plugin::PreparedPlugin>),
}

pub(super) use source_drive::SourceDrive;

#[doc = "Selects the request's active connections in canonical order."]
pub(super) fn select(
    engine: &Engine,
    selection: ConnectionSyncSelection,
) -> Result<Vec<ConnectionDescriptor>, ConnectionSyncError> {
    let read = engine.read().or(Err(ConnectionSyncError::Storage))?;
    selection::select(&read, selection)
}

#[doc = "Whether a selected connection syncs from a provider: neither import-only nor unconfigured."]
pub(super) fn has_provider_sync(descriptor: &ConnectionDescriptor) -> bool {
    !selection::is_import_only(descriptor.connection.kind)
        && descriptor
            .configuration
            .as_ref()
            .and_then(|record| record.configuration.settings.as_ref())
            .is_some()
}

pub(super) fn prepare(
    engine: &Engine,
    request: &ConnectionSyncRequest,
) -> Result<Prepared, ConnectionSyncError> {
    let read = engine.read().or(Err(ConnectionSyncError::Storage))?;
    let descriptors = selection::select(&read, request.selection)?;
    let plan = preflight::plan(engine, &read, request, descriptors)?;
    let mut captured = managed::capture(&read, request, &plan.selected, &plan.occurrences)?;
    let mut sources = Vec::with_capacity(plan.selected.len());
    for source in plan.selected {
        sources.push(prepare_source(engine, request, source, &mut captured)?);
    }
    let materials = managed::records(&read, &sources, &captured)?;
    Ok(Prepared { sources, materials })
}

fn prepare_source(
    engine: &Engine,
    request: &ConnectionSyncRequest,
    source: preflight::SelectedSource,
    materials: &mut material::CapturedRuntimeMaterials,
) -> Result<PreparedSource, ConnectionSyncError> {
    let connection_id = source.descriptor.connection.id;
    let family = prepare_family(
        engine,
        &source.descriptor,
        source.archive,
        request,
        materials,
    )?;
    let native = super::native::prepare(
        source.native,
        materials,
        connection_id,
        request.tor_proxy.as_ref(),
    )?;
    Ok(PreparedSource {
        descriptor: source.descriptor,
        family,
        native,
    })
}

fn prepare_family(
    engine: &Engine,
    descriptor: &ConnectionDescriptor,
    archive: Option<crate::connections::chain_sync::ArchivePlan>,
    request: &ConnectionSyncRequest,
    materials: &mut material::CapturedRuntimeMaterials,
) -> Result<PreparedFamily, ConnectionSyncError> {
    if selection::is_import_only(descriptor.connection.kind) {
        return Ok(PreparedFamily::ImportRequired);
    }
    if !has_provider_sync(descriptor) {
        return Ok(PreparedFamily::Unconfigured);
    }
    if let Some(archive) = archive {
        return Ok(PreparedFamily::Archive(Box::new(
            super::onchain::archive::prepare(
                archive,
                descriptor.connection.id,
                request.action,
                materials,
                request.tor_proxy.as_ref(),
            )?,
        )));
    }
    let family = match descriptor.connection.kind {
        ConnectionKind::Address | ConnectionKind::XPub | ConnectionKind::Descriptor => {
            return Err(ConnectionSyncError::Internal);
        }
        ConnectionKind::LiquidDescriptor => PreparedFamily::Liquid(Box::new(
            super::onchain::liquid::prepare(engine, descriptor, request, materials)?,
        )),
        ConnectionKind::CoreLn
        | ConnectionKind::Lnd
        | ConnectionKind::Nwc
        | ConnectionKind::Phoenixd => PreparedFamily::Lightning(Box::new(
            super::lightning::prepare(engine, descriptor, request, materials)?,
        )),
        ConnectionKind::Phoenix | ConnectionKind::Custom | ConnectionKind::River => {
            PreparedFamily::ImportRequired
        }
        ConnectionKind::Plugin => PreparedFamily::Plugin(Box::new(super::plugin::prepare(
            engine, descriptor, request,
        )?)),
        _ => return Err(ConnectionSyncError::Internal),
    };
    Ok(family)
}

pub(super) fn recheck(engine: &Engine, prepared: &Prepared) -> Result<(), ConnectionSyncError> {
    let read = engine.read().or(Err(ConnectionSyncError::Storage))?;
    for source in &prepared.sources {
        recheck_source(engine, &read, source)?;
    }
    Ok(())
}

fn recheck_source(
    engine: &Engine,
    read: &EngineRead<'_>,
    source: &PreparedSource,
) -> Result<(), ConnectionSyncError> {
    let current = read
        .connection_descriptor(source.descriptor.connection.id)
        .or(Err(ConnectionSyncError::Storage))?
        .ok_or(ConnectionSyncError::StaleSource)?;
    if current != source.descriptor || current.connection.state != ConnectionState::Active {
        return Err(ConnectionSyncError::StaleSource);
    }
    match &source.family {
        PreparedFamily::ImportRequired | PreparedFamily::Unconfigured => {}
        PreparedFamily::Archive(value) => super::onchain::archive::recheck(engine, value)?,
        PreparedFamily::Liquid(value) => super::onchain::liquid::recheck(engine, value)?,
        PreparedFamily::Lightning(value) => super::lightning::recheck(engine, value)?,
        PreparedFamily::Plugin(value) => {
            super::plugin::recheck(engine, current.connection.id, value)?;
        }
    }
    super::native::recheck(engine, current.connection.id, &source.native)
}

impl Engine {
    pub(crate) fn prepare_backup_credentials(&mut self) -> Result<(), crate::EngineError> {
        let descriptors = selection::active_descriptors(&self.read()?).map_err(|error| {
            clams_storage_sqlite::api::StorageError::InvalidInput(error.to_string())
        })?;
        for descriptor in descriptors {
            if descriptor
                .configuration
                .as_ref()
                .and_then(|record| record.configuration.settings.as_ref())
                .is_none()
            {
                continue;
            }
            let id = descriptor.connection.id;
            let request = ConnectionSyncRequest {
                tor_proxy: None,
                selection: ConnectionSyncSelection::One(id),
                action: ConnectionSyncAction::Resume,
                invocation: super::model::ConnectionSyncInvocation {
                    observed_at: clams_source::Timestamp::new(0, 0).map_err(|error| {
                        clams_storage_sqlite::api::StorageError::backend(
                            "unix epoch timestamp",
                            error,
                        )
                    })?,
                },
                material_base: self.root_path().to_path_buf(),
            };
            let recovery = if descriptor.connection.kind == ConnectionKind::LiquidDescriptor {
                "update the connection with its confidential viewing descriptors"
            } else {
                "save its credential files on the connection"
            };
            let prepared = prepare(self, &request).map_err(|error| {
                clams_storage_sqlite::api::StorageError::InvalidInput(format!(
                    "cannot include credentials for connection {id}: {error}; {recovery}"
                ))
            })?;
            recheck(self, &prepared).map_err(|error| {
                clams_storage_sqlite::api::StorageError::InvalidInput(format!(
                    "cannot include credentials for connection {id}: {error}; {recovery}"
                ))
            })?;
            if !prepared.materials.is_empty() {
                self.store
                    .replace_connection_materials(&prepared.materials)?;
            }
        }
        Ok(())
    }
}
