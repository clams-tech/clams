#![doc = "Archive source and limits for reading Core Lightning observations."]

use crate::ProjectionError;
use crate::cause::because;
use crate::connections::archived_record::{
    ArchivedRecord, Decoded, RecordScope, Rows, read_records, visit_pages,
};
use clams_ledger::ConnectionId;
use clams_source::{DatasetKind, RecordEncoding, SourceLimits};
use clams_storage_sqlite::api::catalogue::CoreLnConnectionConfiguration;
use clams_storage_sqlite::{LndRecordKind, SqliteStore, StoredLndRecord};

#[doc = r" Everything needed to read archived records."]
pub(crate) struct ArchiveSource<'a> {
    pub(crate) store: &'a SqliteStore,
    pub(crate) settings: &'a CoreLnConnectionConfiguration,
    pub(crate) connection_id: ConnectionId,
}

#[doc = r" Decode limits for this kind's retained source records."]
pub(crate) fn source_limits() -> SourceLimits {
    SourceLimits {
        max_payload_bytes: u64::try_from(super::super::MAX_RESPONSE_BYTES).unwrap_or(u64::MAX),
        max_fact_bytes: clams_storage_sqlite::api::MAX_PAGE_BYTES,
        max_edges: 1000,
    }
}

fn record_kind(dataset: DatasetKind) -> Option<LndRecordKind> {
    match dataset {
        DatasetKind::Invoices => Some(LndRecordKind::Invoices),
        DatasetKind::Payments => Some(LndRecordKind::Payments),
        DatasetKind::Forwards => Some(LndRecordKind::Forwards),
        DatasetKind::ChannelMovements => Some(LndRecordKind::ChannelMoves),
        DatasetKind::ChainMovements => Some(LndRecordKind::ChainMoves),
        DatasetKind::Channels
        | DatasetKind::Transactions
        | DatasetKind::OpenChannels
        | DatasetKind::ClosedChannels => None,
    }
}

fn scope(source: &ArchiveSource<'_>) -> Result<RecordScope, ProjectionError> {
    let scope = source
        .settings
        .source_scope()
        .map_err(ProjectionError::SourceStorage)?;
    Ok(RecordScope {
        connection_id: source.connection_id,
        source_version: clams_source::cln_rest::source_version(),
        network: scope.network(),
        participant: scope.participant().clone(),
        normalization_version: clams_source::cln_rest::normalization_version(),
        limits: source_limits(),
    })
}

fn record(
    scope: &RecordScope,
    dataset: DatasetKind,
    stored: StoredLndRecord,
    decoder_version: u32,
) -> Result<(ArchivedRecord, Decoded), ProjectionError> {
    scope
        .record(
            dataset,
            stored.record.bytes,
            RecordEncoding::Json,
            decoder_version,
        )
        .map_err(because(ProjectionError::InvalidRequest(
            "archived Core Lightning record is not a valid source record",
        )))
}

fn kind_of(dataset: DatasetKind) -> Result<LndRecordKind, ProjectionError> {
    record_kind(dataset).ok_or(ProjectionError::InvalidRequest(
        "dataset has no archived Core Lightning records",
    ))
}

#[doc = r" Visits the archived `rows` of `dataset` as records decoded under `decoder_version`."]
pub(crate) fn visit_archived_records(
    source: &ArchiveSource<'_>,
    dataset: DatasetKind,
    decoder_version: u32,
    rows: Rows,
    mut visit: impl FnMut(ArchivedRecord, Decoded) -> Result<(), ProjectionError>,
) -> Result<(), ProjectionError> {
    let kind = kind_of(dataset)?;
    let scope = scope(source)?;
    visit_pages(
        source.store,
        source.connection_id,
        kind,
        rows,
        |stored| record(&scope, dataset, stored, decoder_version),
        |(record, decoded)| visit(record, decoded),
    )
}

#[doc = r" Reads the archived records with these provider ids, each decoded once under `decoder_version`, in"]
#[doc = r" input order; a provider id the archive lacks yields `None`."]
pub(crate) fn archived_records(
    source: &ArchiveSource<'_>,
    dataset: DatasetKind,
    provider_ids: &[Vec<u8>],
    decoder_version: u32,
) -> Result<Vec<Option<(ArchivedRecord, Decoded)>>, ProjectionError> {
    let scope = scope(source)?;
    read_records(
        source.store,
        source.connection_id,
        kind_of(dataset)?,
        provider_ids,
        |stored| record(&scope, dataset, stored, decoder_version),
    )
}

#[doc = r" How many records of `dataset` the connection's archive holds."]
pub(crate) fn record_count(
    source: &ArchiveSource<'_>,
    dataset: DatasetKind,
) -> Result<u64, ProjectionError> {
    source
        .store
        .lnd_record_count(source.connection_id, kind_of(dataset)?)
        .map_err(ProjectionError::SourceStorage)
}
