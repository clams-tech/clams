#![doc = "Plans the journal source for a Lightning node connection whose archive holds a completed sync."]

use crate::connections::{
    bitcoin_asset::registered_native_bitcoin_asset, node_connection::options::lightning_options,
};
use crate::projection::process::{ArchivedRecords, JournalSource, ProcessArchivedPlan};
use crate::projection::{ArchivedSourceBinding, ScopedArchiveProfile};
use crate::{Engine, EngineRead, ProjectionError};
use clams_ledger::ConnectionId;
use clams_source::NormalizationVersion;
use clams_storage_sqlite::api::catalogue::{
    ConnectionSettings, CoreLnConnectionConfiguration, LndConnectionConfiguration, LndTransport,
};

#[doc = r" The saved settings of one Lightning node connection."]
#[derive(Clone, Copy)]
enum Node<'settings> {
    CoreLn(&'settings CoreLnConnectionConfiguration),
    Lnd(&'settings LndConnectionConfiguration),
}

impl Node<'_> {
    fn completed(
        self,
        engine: &Engine,
        connection_id: ConnectionId,
    ) -> Result<bool, ProjectionError> {
        let completed_at = match self {
            Self::CoreLn(_) => {
                engine
                    .store
                    .read_cln_resume(connection_id)
                    .map_err(ProjectionError::SourceStorage)?
                    .completed_at
            }
            Self::Lnd(_) => {
                engine
                    .store
                    .read_lnd_resume(connection_id)
                    .map_err(ProjectionError::SourceStorage)?
                    .completed_at
            }
        };
        Ok(completed_at.is_some())
    }

    fn network(self) -> bitcoin::Network {
        match self {
            Self::CoreLn(settings) => settings.network,
            Self::Lnd(settings) => settings.network,
        }
    }

    fn normalization_version(self) -> NormalizationVersion {
        match self {
            Self::CoreLn(_) => clams_source::cln_rest::normalization_version(),
            Self::Lnd(settings) => settings.transport.normalization_version(),
        }
    }

    const fn profile(self) -> ScopedArchiveProfile {
        match self {
            Self::CoreLn(_) => ScopedArchiveProfile::CoreLnUpdatedHistory,
            Self::Lnd(settings) => match settings.transport {
                LndTransport::Rest => ScopedArchiveProfile::LndCurrentState,
                LndTransport::Grpc | LndTransport::Lnc => ScopedArchiveProfile::LndGrpcCurrentState,
            },
        }
    }

    fn source_scope(self) -> Result<clams_storage_sqlite::api::IngestSourceScope, ProjectionError> {
        match self {
            Self::CoreLn(settings) => settings.source_scope(),
            Self::Lnd(settings) => settings.source_scope(),
        }
        .map_err(ProjectionError::SourceStorage)
    }

    fn records(self) -> (JournalSource, ArchivedRecords) {
        match self {
            Self::CoreLn(settings) => (
                JournalSource::CoreLn,
                ArchivedRecords::CoreLn(crate::connections::core_ln::archive::ArchiveInput {
                    settings: settings.clone(),
                }),
            ),
            Self::Lnd(settings) => (
                JournalSource::Lnd,
                ArchivedRecords::Lnd(crate::connections::lnd::archive::ArchiveInput {
                    settings: settings.clone(),
                }),
            ),
        }
    }
}

#[doc = r" Plans the journal source for a Core Lightning or LND connection whose archive holds a"]
#[doc = r" completed sync. Returns `None` for any other connection and while no sync has completed."]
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
    let node = match configuration.configuration.settings.as_ref() {
        Some(ConnectionSettings::CoreLn(settings)) => Node::CoreLn(settings),
        Some(ConnectionSettings::Lnd(settings)) => Node::Lnd(settings),
        _ => return Ok(None),
    };
    if !node.completed(engine, connection_id)? {
        return Ok(None);
    }
    let data_revision = read
        .view()
        .connection_data_revision(connection_id)
        .map_err(ProjectionError::SourceStorage)?;
    let bitcoin_asset = registered_native_bitcoin_asset(read, ProjectionError::SourceStorage)?;
    let normalization_version = node.normalization_version();
    let options = lightning_options(
        read,
        node.network(),
        (bitcoin_asset, connection_id),
        normalization_version.decoder,
    )?;
    let binding = ArchivedSourceBinding {
        profile: node.profile(),
        connection_id,
        connection_generation: descriptor.connection.generation.0,
        configuration_revision: configuration.revision.0,
        configuration_reference: configuration.configuration.config_reference.clone(),
        data_revision,
        bitcoin_asset: bitcoin_asset.to_string(),
        source_scope: node.source_scope()?,
        normalization_version,
    };
    let (source, archive) = node.records();
    Ok(Some(ProcessArchivedPlan {
        source,
        connection_id,
        binding,
        options,
        archive,
    }))
}
