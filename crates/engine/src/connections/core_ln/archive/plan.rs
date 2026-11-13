#![doc = "Plans the journal source for a connection whose archive holds a completed Core Lightning sync."]

use crate::connections::{
    bitcoin_asset::registered_native_bitcoin_asset, node_connection::options::lightning_options,
};
use crate::projection::process::{JournalSource, ProcessArchivedPlan};
use crate::projection::{ArchivedSourceBinding, ScopedArchiveProfile};
use crate::{Engine, EngineRead, ProjectionError};
use clams_ledger::ConnectionId;
use clams_storage_sqlite::api::catalogue::{ConnectionSettings, CoreLnConnectionConfiguration};

#[doc = r" Settings of the archived sync behind a planned source."]
#[derive(Clone)]
pub(crate) struct ArchiveInput {
    pub(crate) settings: CoreLnConnectionConfiguration,
}

#[doc = r" Plans the journal source for a connection whose archive holds a completed Core Lightning"]
#[doc = r" sync. Returns `None` while the archive has no completed sync."]
pub(crate) fn archive_plan(
    engine: &Engine,
    read: &EngineRead<'_>,
    connection_id: ConnectionId,
) -> Result<Option<ProcessArchivedPlan>, ProjectionError> {
    let Some(descriptor) = read
        .connection_descriptor(connection_id)
        .map_err(ProjectionError::SourceStorage)?
    else {
        return Ok(None);
    };
    let Some(configuration) = descriptor.configuration.as_ref() else {
        return Ok(None);
    };
    let Some(ConnectionSettings::CoreLn(settings)) = configuration.configuration.settings.as_ref()
    else {
        return Ok(None);
    };
    let resume = engine
        .store
        .read_cln_resume(connection_id)
        .map_err(ProjectionError::SourceStorage)?;
    if super::completed_at(&resume, settings).is_none() {
        return Ok(None);
    }
    let data_revision = read
        .view()
        .connection_data_revision(connection_id)
        .map_err(ProjectionError::SourceStorage)?;
    let bitcoin_asset = registered_native_bitcoin_asset(read, ProjectionError::SourceStorage)?;
    let normalization_version = clams_source::cln_rest::normalization_version();
    let options = lightning_options(
        read,
        settings.network,
        (bitcoin_asset, connection_id),
        normalization_version.decoder,
    )?;
    let binding = ArchivedSourceBinding {
        profile: ScopedArchiveProfile::CoreLnUpdatedHistory,
        connection_id,
        connection_generation: descriptor.connection.generation.0,
        configuration_revision: configuration.revision.0,
        configuration_reference: configuration.configuration.config_reference.clone(),
        data_revision,
        bitcoin_asset: bitcoin_asset.to_string(),
        source_scope: settings
            .source_scope()
            .map_err(ProjectionError::SourceStorage)?,
        normalization_version,
    };
    Ok(Some(ProcessArchivedPlan {
        source: JournalSource::CoreLn,
        connection_id,
        binding,
        options,
        archive: crate::projection::process::ArchivedRecords::CoreLn(ArchiveInput {
            settings: settings.clone(),
        }),
    }))
}
