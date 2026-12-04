#![doc = "Plans the journal source for a Lightning node connection whose archive holds a completed sync or offline imports."]

use crate::connections::{
    bitcoin_asset::registered_native_bitcoin_asset,
    core_ln::archive::{ArchiveBinding as CoreLnBinding, ArchiveInput as CoreLnArchiveInput},
    lnd::archive::{ArchiveBinding as LndBinding, ArchiveInput as LndArchiveInput},
    node_connection::options::lightning_options,
};
use crate::projection::process::{ArchivedRecords, JournalSource, ProcessArchivedPlan};
use crate::projection::{ArchivedSourceBinding, ScopedArchiveProfile};
use crate::{Engine, EngineRead, ProjectionError};
use clams_ledger::ConnectionId;
use clams_source::NormalizationVersion;
use clams_storage_sqlite::api::catalogue::{ConnectionSettings, LndTransport};
use clams_storage_sqlite::api::{ConnectionKind, ConnectionState};

#[doc = r" The saved settings or offline binding of one Lightning node connection."]
enum Node {
    CoreLn(CoreLnBinding),
    Lnd(LndBinding),
}

#[doc = "Whether a Core Lightning live sync has started storing cursors without reaching completion."]
pub(crate) const fn cln_live_sync_incomplete(resume: &clams_storage_sqlite::ClnResume) -> bool {
    resume.completed_at.is_none()
        && (resume.invoices > 0
            || resume.payments > 0
            || resume.forwards > 0
            || resume.channel_moves > 0
            || resume.chain_moves > 0
            || resume.tip.is_some())
}

#[doc = "Whether an LND live sync has started storing cursors without reaching completion."]
pub(crate) fn lnd_live_sync_incomplete(resume: &clams_storage_sqlite::LndResume) -> bool {
    resume.completed_at.is_none()
        && (resume.invoices != clams_storage_sqlite::LndInvoiceCursor::default()
            || resume.payments != clams_storage_sqlite::LndPaymentCursor::default()
            || resume.forwards != clams_storage_sqlite::LndForwardCursor::default()
            || resume.transactions != clams_storage_sqlite::LndTransactionCursor::default())
}

impl Node {
    fn ready_for_journals(
        &self,
        engine: &Engine,
        connection_id: ConnectionId,
    ) -> Result<bool, ProjectionError> {
        let (completed, incomplete_live) = match self {
            Self::CoreLn(_) => {
                let resume = engine
                    .store
                    .read_cln_resume(connection_id)
                    .map_err(ProjectionError::SourceStorage)?;
                (
                    resume.completed_at.is_some(),
                    cln_live_sync_incomplete(&resume),
                )
            }
            Self::Lnd(_) => {
                let resume = engine
                    .store
                    .read_lnd_resume(connection_id)
                    .map_err(ProjectionError::SourceStorage)?;
                (
                    resume.completed_at.is_some(),
                    lnd_live_sync_incomplete(&resume),
                )
            }
        };
        if completed {
            return Ok(true);
        }
        if incomplete_live {
            return Ok(false);
        }
        engine
            .store
            .has_node_archive_records(connection_id)
            .map_err(ProjectionError::SourceStorage)
    }

    const fn network(&self) -> bitcoin::Network {
        match self {
            Self::CoreLn(binding) => binding.network(),
            Self::Lnd(binding) => binding.network(),
        }
    }

    fn normalization_version(&self) -> NormalizationVersion {
        match self {
            Self::CoreLn(_) => clams_source::cln_rest::normalization_version(),
            Self::Lnd(binding) => binding.transport().normalization_version(),
        }
    }

    const fn profile(&self) -> ScopedArchiveProfile {
        match self {
            Self::CoreLn(_) => ScopedArchiveProfile::CoreLnUpdatedHistory,
            Self::Lnd(binding) => match binding.transport() {
                LndTransport::Rest => ScopedArchiveProfile::LndCurrentState,
                LndTransport::Grpc | LndTransport::Lnc | _ => {
                    ScopedArchiveProfile::LndGrpcCurrentState
                }
            },
        }
    }

    fn source_scope(
        &self,
        connection_id: ConnectionId,
    ) -> Result<clams_storage_sqlite::api::IngestSourceScope, ProjectionError> {
        match self {
            Self::CoreLn(binding) => binding.source_scope(connection_id),
            Self::Lnd(binding) => binding.source_scope(connection_id),
        }
        .map_err(ProjectionError::SourceStorage)
    }

    fn records(self) -> (JournalSource, ArchivedRecords) {
        match self {
            Self::CoreLn(binding) => (
                JournalSource::CoreLn,
                ArchivedRecords::CoreLn(CoreLnArchiveInput { binding }),
            ),
            Self::Lnd(binding) => (
                JournalSource::Lnd,
                ArchivedRecords::Lnd(LndArchiveInput { binding }),
            ),
        }
    }
}

fn resolve_node(
    engine: &Engine,
    descriptor: &crate::connections::ConnectionDescriptor,
) -> Result<Option<Node>, ProjectionError> {
    if descriptor.connection.state != ConnectionState::Active {
        return Ok(None);
    }
    let id = descriptor.connection.id;
    let settings = descriptor
        .configuration
        .as_ref()
        .and_then(|record| record.configuration.settings.as_ref());
    match (descriptor.connection.kind, settings) {
        (ConnectionKind::CoreLn, Some(ConnectionSettings::CoreLn(settings))) => Ok(Some(
            Node::CoreLn(CoreLnBinding::Configured(settings.clone())),
        )),
        (ConnectionKind::Lnd, Some(ConnectionSettings::Lnd(settings))) => {
            Ok(Some(Node::Lnd(LndBinding::Configured(settings.clone()))))
        }
        (ConnectionKind::CoreLn, None) => Ok(engine
            .store
            .stored_bitcoin_network(id)
            .map_err(ProjectionError::SourceStorage)?
            .map(|network| Node::CoreLn(CoreLnBinding::Offline { network }))),
        (ConnectionKind::Lnd, None) => Ok(engine
            .store
            .stored_bitcoin_network(id)
            .map_err(ProjectionError::SourceStorage)?
            .map(|network| Node::Lnd(LndBinding::Offline { network }))),
        _ => Ok(None),
    }
}

#[doc = r" Plans the journal source for a Core Lightning or LND connection whose archive holds a"]
#[doc = r" completed sync or offline imported records."]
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
    let Some(node) = resolve_node(engine, &descriptor)? else {
        return Ok(None);
    };
    if !node.ready_for_journals(engine, connection_id)? {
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
    let configuration_revision = descriptor
        .configuration
        .as_ref()
        .map_or(0, |record| record.revision.0);
    let configuration_reference = descriptor.configuration.as_ref().map_or_else(
        || descriptor.connection.config_reference.clone(),
        |record| record.configuration.config_reference.clone(),
    );
    let binding = ArchivedSourceBinding {
        profile: node.profile(),
        connection_id,
        connection_generation: descriptor.connection.generation.0,
        configuration_revision,
        configuration_reference,
        data_revision,
        bitcoin_asset: bitcoin_asset.to_string(),
        source_scope: node.source_scope(connection_id)?,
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
