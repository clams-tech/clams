#![doc = "Archive source and limits for reading LND observations."]

use super::ArchiveBinding;
use crate::ProjectionError;
use crate::cause::because;
use crate::connections::archived_record::{
    ArchivedRecord, Decoded, RecordScope, Rows, read_records, visit_pages,
};
use clams_ledger::ConnectionId;
use clams_source::{DatasetKind, RecordEncoding, SourceLimits};
use clams_storage_sqlite::api::catalogue::LndTransport;
use clams_storage_sqlite::{LndChannelState, LndRecordEncoding, LndRecordKind, SqliteStore};

#[doc = r" Everything needed to read archived records."]
pub(crate) struct ArchiveSource<'a> {
    pub(crate) store: &'a SqliteStore,
    pub(crate) binding: &'a ArchiveBinding,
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
        DatasetKind::OpenChannels => Some(LndRecordKind::Channels(LndChannelState::Open)),
        DatasetKind::ClosedChannels => Some(LndRecordKind::Channels(LndChannelState::Closed)),
        DatasetKind::Channels
        | DatasetKind::Transactions
        | DatasetKind::ChannelMovements
        | DatasetKind::ChainMovements => None,
    }
}

fn expected_encoding(transport: LndTransport) -> LndRecordEncoding {
    match transport {
        LndTransport::Rest => LndRecordEncoding::Json,
        LndTransport::Grpc | LndTransport::Lnc => LndRecordEncoding::Protobuf,
    }
}

struct Rebuild {
    scope: RecordScope,
    expected: LndRecordEncoding,
}

impl Rebuild {
    fn new(source: &ArchiveSource<'_>) -> Result<Self, ProjectionError> {
        let scope = source
            .binding
            .source_scope(source.connection_id)
            .map_err(ProjectionError::SourceStorage)?;
        let transport = source.binding.transport();
        Ok(Self {
            scope: RecordScope {
                connection_id: source.connection_id,
                source_version: transport.source_version(),
                network: scope.network(),
                participant: scope.participant().clone(),
                normalization_version: transport.normalization_version(),
                limits: source_limits(),
            },
            expected: expected_encoding(transport),
        })
    }

    fn record(
        &self,
        dataset: DatasetKind,
        stored: clams_storage_sqlite::StoredLndRecord,
        decoder_version: u32,
    ) -> Result<(ArchivedRecord, Decoded), ProjectionError> {
        if stored.record.encoding != self.expected {
            return Err(ProjectionError::InvalidRequest(
                "archived LND record encoding differs from the configured transport",
            ));
        }
        let encoding = match stored.record.encoding {
            LndRecordEncoding::Json => RecordEncoding::Json,
            LndRecordEncoding::Protobuf => RecordEncoding::Protobuf,
        };
        self.scope
            .record(dataset, stored.record.bytes, encoding, decoder_version)
            .map_err(because(ProjectionError::InvalidRequest(
                "archived LND record is not a valid source record",
            )))
    }
}

fn kind_of(dataset: DatasetKind) -> Result<LndRecordKind, ProjectionError> {
    record_kind(dataset).ok_or(ProjectionError::InvalidRequest(
        "dataset has no archived LND records",
    ))
}

#[doc = r" Visits the archived `rows` of `dataset` as records decoded under `decoder_version`, in"]
#[doc = r" provider-id order."]
pub(crate) fn visit_archived_records(
    source: &ArchiveSource<'_>,
    dataset: DatasetKind,
    decoder_version: u32,
    rows: Rows,
    mut visit: impl FnMut(ArchivedRecord, Decoded) -> Result<(), ProjectionError>,
) -> Result<(), ProjectionError> {
    let kind = kind_of(dataset)?;
    let rebuild = Rebuild::new(source)?;
    visit_pages(
        source.store,
        source.connection_id,
        kind,
        rows,
        |stored| rebuild.record(dataset, stored, decoder_version),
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
    let rebuild = Rebuild::new(source)?;
    read_records(
        source.store,
        source.connection_id,
        kind_of(dataset)?,
        provider_ids,
        |stored| rebuild.record(dataset, stored, decoder_version),
    )
}

#[doc = r" How many records of `dataset` the connection's archive holds."]
pub(crate) fn record_count(
    source: &ArchiveSource<'_>,
    dataset: DatasetKind,
) -> Result<u64, ProjectionError> {
    let kind = record_kind(dataset).ok_or(ProjectionError::InvalidRequest(
        "dataset has no archived LND records",
    ))?;
    source
        .store
        .lnd_record_count(source.connection_id, kind)
        .map_err(ProjectionError::SourceStorage)
}
