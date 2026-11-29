#![doc = "Where an LND connection's completed sync or offline import archive is read from, and the cap on wallet output claims per LND transaction."]

use super::{Engine, ProjectionError, SourceVersion};
use crate::connections::lnd::archive::{ArchiveBinding, ArchiveInput};
use clams_ledger::ConnectionId;
use clams_storage_sqlite::api::catalogue::{ConnectionSettings, LndTransport};
use clams_storage_sqlite::api::{ConnectionKind, ConnectionState};

#[doc = r" Most wallet output claims one LND transaction may carry into archive."]
pub(super) const MAX_OUTPUT_CLAIMS_PER_TRANSACTION: usize = 1000;

pub(super) struct NativeOrigin {
    pub(super) label: String,
    pub(super) snapshot_record: String,
    pub(super) source_version: SourceVersion,
    pub(super) transport: LndTransport,
    pub(super) network: bitcoin::Network,
    pub(super) complete: bool,
    pub(super) archive: ArchiveInput,
}

pub(super) fn native_origin(
    engine: &Engine,
    connection_id: ConnectionId,
) -> Result<Option<NativeOrigin>, ProjectionError> {
    let read = engine.read().map_err(ProjectionError::SourceStorage)?;
    let Some(descriptor) = read
        .connection_descriptor(connection_id)
        .map_err(ProjectionError::SourceStorage)?
    else {
        return Ok(None);
    };
    if descriptor.connection.kind != ConnectionKind::Lnd
        || descriptor.connection.state != ConnectionState::Active
    {
        return Ok(None);
    }
    let configured = descriptor
        .configuration
        .as_ref()
        .and_then(|record| record.configuration.settings.as_ref())
        .is_some_and(|settings| matches!(settings, ConnectionSettings::Lnd(_)));
    let binding = if configured {
        let state = crate::connections::lnd::validated_lnd_state(&read, connection_id).map_err(
            ProjectionError::invalid_because("LND configuration or run is unavailable or changed"),
        )?;
        ArchiveBinding::Configured(state.settings)
    } else {
        let Some(network) = engine
            .store
            .stored_bitcoin_network(connection_id)
            .map_err(ProjectionError::SourceStorage)?
        else {
            return Ok(None);
        };
        ArchiveBinding::Offline { network }
    };
    let resume = engine
        .store
        .read_lnd_resume(connection_id)
        .map_err(ProjectionError::SourceStorage)?;
    let complete = resume.completed_at.is_some();
    if crate::connections::node_connection::archive_plan::lnd_live_sync_incomplete(&resume)
        || (!complete
            && !engine
                .store
                .has_node_archive_records(connection_id)
                .map_err(ProjectionError::SourceStorage)?)
    {
        return Ok(None);
    }
    let data_revision = read
        .view()
        .connection_data_revision(connection_id)
        .map_err(ProjectionError::SourceStorage)?;
    let transport = binding.transport();
    let network = binding.network();
    Ok(Some(NativeOrigin {
        label: "archive".to_owned(),
        snapshot_record: clams_storage_sqlite::api::archive::archive_run_id(
            &connection_id.to_string(),
            data_revision,
        ),
        source_version: transport.source_version(),
        transport,
        network,
        complete,
        archive: ArchiveInput { binding },
    }))
}
