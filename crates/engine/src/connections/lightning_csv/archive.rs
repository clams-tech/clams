#![doc = "Reads mapped Lightning records through the native settlement and link-key pipeline."]

use crate::connections::archived_record::{
    ArchivedRecord, Decoded, Rows, read_records, visit_pages,
};
use crate::projection::process::{ArchivedRecords, JournalSource, ProcessArchivedPlan};
use crate::projection::{ArchivedSourceBinding, ScopedArchiveProfile};
use crate::{Engine, EngineRead, ProjectionError};
use bitcoin::Network;
use clams_ledger::ConnectionId;
use clams_source::{
    DatasetKind, DecodedFact, DecodedRecord, NormalizationVersion, ParticipantId, RecordEncoding,
    SourceRecordId,
};
use clams_storage_sqlite::api::IngestSourceScope;
use clams_storage_sqlite::{LndRecordKind, StoredLndRecord};

const VERSION: NormalizationVersion = NormalizationVersion {
    decoder: clams_source::CURRENT_DECODER_VERSION,
    schema: 1,
    policy: 1,
    ownership: 1,
};

#[doc = "Captures one Custom Lightning CSV archive for partial-history projection."]
pub(crate) fn plan(
    engine: &Engine,
    read: &EngineRead<'_>,
    descriptor: &crate::connections::ConnectionDescriptor,
) -> Result<Option<ProcessArchivedPlan>, ProjectionError> {
    let id = descriptor.connection.id;
    let Some(network) = super::projection_network(&engine.store, id)? else {
        return Ok(None);
    };
    let asset = crate::connections::bitcoin_asset::registered_native_bitcoin_asset(
        read,
        ProjectionError::SourceStorage,
    )?;
    let options = crate::connections::node_connection::options::lightning_options(
        read,
        network,
        (asset, id),
        VERSION.decoder,
    )?;
    let binding = ArchivedSourceBinding {
        profile: ScopedArchiveProfile::LightningCsv,
        connection_id: id,
        connection_generation: descriptor.connection.generation.0,
        configuration_revision: descriptor
            .configuration
            .as_ref()
            .map_or(0, |row| row.revision.0),
        configuration_reference: descriptor.connection.config_reference.clone(),
        data_revision: read
            .view()
            .connection_data_revision(id)
            .map_err(ProjectionError::SourceStorage)?,
        bitcoin_asset: asset.to_string(),
        source_scope: scope(network, id)?,
        normalization_version: VERSION,
    };
    Ok(Some(ProcessArchivedPlan {
        source: JournalSource::LightningCsv,
        connection_id: id,
        options,
        binding,
        archive: ArchivedRecords::LightningCsv,
    }))
}

fn scope(network: Network, id: ConnectionId) -> Result<IngestSourceScope, ProjectionError> {
    let participant = ParticipantId::new(&format!("lightning-csv:{id}")).map_err(
        ProjectionError::invalid_because("invalid Lightning CSV participant"),
    )?;
    IngestSourceScope::try_new(
        &clams_source::lightning_csv::source_version(),
        network.into(),
        &participant,
    )
    .map_err(ProjectionError::SourceStorage)
}

fn row(
    plan: &ProcessArchivedPlan,
    dataset: DatasetKind,
    stored: StoredLndRecord,
) -> Result<(ArchivedRecord, Decoded), ProjectionError> {
    let scope = &plan.binding.source_scope;
    let provider_id = std::str::from_utf8(&stored.provider_id).map_err(
        ProjectionError::invalid_because("invalid stored Lightning CSV identity"),
    )?;
    let source_id = SourceRecordId::new(provider_id).map_err(ProjectionError::invalid_because(
        "invalid stored Lightning CSV identity",
    ))?;
    let fact: DecodedFact = serde_json::from_slice(&stored.record.bytes)?;
    let decoded = DecodedRecord {
        source_id: source_id.clone(),
        source_order: None,
        source_event_time: None,
        fact,
    };
    let record = ArchivedRecord {
        connection_id: plan.connection_id,
        dataset,
        source_id,
        source_version: scope.source_version().clone(),
        bytes: stored.record.bytes,
        encoding: RecordEncoding::Json,
        network: scope.network(),
        participant: scope.participant().clone(),
        normalization_version: VERSION,
    };
    Ok((record, Ok(decoded)))
}

fn kind(dataset: DatasetKind) -> Result<LndRecordKind, ProjectionError> {
    match dataset {
        DatasetKind::Invoices => Ok(LndRecordKind::Invoices),
        DatasetKind::Payments => Ok(LndRecordKind::Payments),
        DatasetKind::Forwards => Ok(LndRecordKind::Forwards),
        DatasetKind::Channels => Ok(LndRecordKind::AllChannels),
        DatasetKind::ChannelMovements => Ok(LndRecordKind::ChannelMoves),
        DatasetKind::ChainMovements => Ok(LndRecordKind::ChainMoves),
        DatasetKind::Transactions | DatasetKind::OpenChannels | DatasetKind::ClosedChannels => Err(
            ProjectionError::InvalidRequest("unsupported Lightning CSV archive dataset"),
        ),
    }
}

#[doc = "Visits mapped records in provider-identity order for full native Lightning projection."]
pub(crate) fn visit(
    engine: &Engine,
    plan: &ProcessArchivedPlan,
    dataset: DatasetKind,
    rows: Rows,
    mut visit: impl FnMut(ArchivedRecord, Decoded) -> Result<(), ProjectionError>,
) -> Result<(), ProjectionError> {
    visit_pages(
        &engine.store,
        plan.connection_id,
        kind(dataset)?,
        rows,
        |stored| row(plan, dataset, stored),
        |(record, decoded)| visit(record, decoded),
    )
}

#[doc = "Reads mapped records by source identity for incremental native Lightning projection."]
pub(crate) fn records(
    engine: &Engine,
    plan: &ProcessArchivedPlan,
    dataset: DatasetKind,
    provider_ids: &[Vec<u8>],
) -> Result<Vec<Option<(ArchivedRecord, Decoded)>>, ProjectionError> {
    read_records(
        &engine.store,
        plan.connection_id,
        kind(dataset)?,
        provider_ids,
        |stored| row(plan, dataset, stored),
    )
}

#[doc = "Counts mapped records of the dataset in the existing node archive."]
pub(crate) fn count(
    engine: &Engine,
    connection_id: ConnectionId,
    dataset: DatasetKind,
) -> Result<u64, ProjectionError> {
    engine
        .store
        .lnd_record_count(connection_id, kind(dataset)?)
        .map_err(ProjectionError::SourceStorage)
}
