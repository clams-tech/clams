#![doc = r" One archived Lightning provider row with the source facts planning reads, built straight from the stored `ln_*` row."]

use crate::ProjectionError;
use clams_ledger::ConnectionId;
use clams_source::{
    AttributionRole, BitcoinNetwork, DatasetKind, DecodedRecord, NormalizationContext,
    NormalizationVersion, NormalizeError, ParticipantId, RecordEncoding, SourceLimits,
    SourceRecordId, SourceVersion, decode_record_versioned, identify_source_record,
};
use clams_storage_sqlite::{LndRecordKind, SqliteStore, StoredLndRecord};


#[doc = r" The source facts one archived provider row is read under."]
pub(crate) struct ArchivedRecord {
    pub(crate) connection_id: ConnectionId,
    pub(crate) dataset: DatasetKind,
    #[doc = r" The record's stable source identity."]
    pub(crate) source_id: SourceRecordId,
    pub(crate) source_version: SourceVersion,
    #[doc = r" The provider's bytes, exactly as stored."]
    pub(crate) bytes: Vec<u8>,
    pub(crate) encoding: RecordEncoding,
    pub(crate) network: BitcoinNetwork,
    pub(crate) participant: ParticipantId,
    pub(crate) normalization_version: NormalizationVersion,
}

#[doc = r" The bytes of an archived record decoded under the planning decoder version, or why they did not decode."]
pub(crate) type Decoded = Result<DecodedRecord, NormalizeError>;

impl ArchivedRecord {
    #[doc = r" Whether the node owns the record: movement datasets are observed beside the node."]
    pub(crate) const fn attribution(&self) -> AttributionRole {
        match self.dataset {
            DatasetKind::ChannelMovements | DatasetKind::ChainMovements => {
                AttributionRole::Observer
            }
            DatasetKind::Invoices
            | DatasetKind::Payments
            | DatasetKind::Forwards
            | DatasetKind::Channels
            | DatasetKind::Transactions
            | DatasetKind::OpenChannels
            | DatasetKind::ClosedChannels => AttributionRole::Owned,
        }
    }

    #[doc = r" The normalization context the record's canonical identity is derived under."]
    pub(crate) fn context(&self, decoder_version: u32) -> NormalizationContext {
        let mut version = self.normalization_version;
        version.decoder = decoder_version;
        NormalizationContext {
            protocol: self.source_version.protocol,
            participant: self.participant.clone(),
            network: self.network,
            version,
            attribution: self.attribution(),
        }
    }
}

#[doc = r" What every archived row of one connection and source version shares."]
pub(crate) struct RecordScope {
    pub(crate) connection_id: ConnectionId,
    pub(crate) source_version: SourceVersion,
    pub(crate) network: BitcoinNetwork,
    pub(crate) participant: ParticipantId,
    pub(crate) normalization_version: NormalizationVersion,
    pub(crate) limits: SourceLimits,
}

impl RecordScope {
    #[doc = r" Reads one stored row of `dataset`, decoding it once under `decoder_version`."]
    #[doc = r""]
    #[doc = r" Bytes that do not decode keep the identity [`identify_source_record`] recovers, and the decode"]
    #[doc = r" error is returned beside the record for planning to report as an issue."]
    pub(crate) fn record(
        &self,
        dataset: DatasetKind,
        bytes: Vec<u8>,
        encoding: RecordEncoding,
        decoder_version: u32,
    ) -> Result<(ArchivedRecord, Decoded), NormalizeError> {
        let decoded = decode(
            &self.source_version,
            dataset,
            &bytes,
            decoder_version,
            self.limits,
        );
        let source_id = if let Ok(decoded) = &decoded {
            decoded.source_id.clone()
        } else {
            identify_source_record(&self.source_version, dataset, &bytes, self.limits)?
        };
        let record = ArchivedRecord {
            connection_id: self.connection_id,
            dataset,
            source_id,
            source_version: self.source_version.clone(),
            bytes,
            encoding,
            network: self.network,
            participant: self.participant.clone(),
            normalization_version: self.normalization_version,
        };
        Ok((record, decoded))
    }
}

#[doc = r" Decodes the bytes of one settlement or movement row under the decoder its source version retains."]
pub(crate) fn decode(
    version: &SourceVersion,
    dataset: DatasetKind,
    bytes: &[u8],
    decoder_version: u32,
    limits: SourceLimits,
) -> Result<DecodedRecord, NormalizeError> {
    if *version != clams_source::lnd_grpc::source_version() {
        return decode_record_versioned(version.protocol, dataset, bytes, decoder_version, limits);
    }
    match dataset {
        DatasetKind::Invoices => {
            clams_source::lnd_grpc::decode_lnd_grpc_invoice_record(bytes, decoder_version, limits)
        }
        DatasetKind::Payments => {
            clams_source::lnd_grpc::decode_lnd_grpc_payment_record(bytes, decoder_version, limits)
        }
        DatasetKind::Forwards => {
            clams_source::lnd_grpc::decode_lnd_grpc_forward_record(bytes, decoder_version, limits)
        }
        DatasetKind::Channels
        | DatasetKind::Transactions
        | DatasetKind::ChannelMovements
        | DatasetKind::ChainMovements
        | DatasetKind::OpenChannels
        | DatasetKind::ClosedChannels => Err(NormalizeError::UnsupportedRecord {
            protocol: version.protocol,
            dataset,
            detail: "LND gRPC settlement rows only",
        }),
    }
}

#[doc = r" Which archived records of a dataset a visit reads."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Rows {
    #[doc = r" Every record."]
    All,
    #[doc = r" The records whose movement exposes no payment-hash link key: those that settle alone."]
    Unlinked,
}

const PAGE_ROWS: usize = 1_000;

const MAX_DECODE_THREADS: usize = 4;

const MIN_PARALLEL_ITEMS: usize = 32;

#[doc = r" Applies `work` to every item and returns the results in input order. Items split into one chunk"]
#[doc = r" per worker thread, at most [`MAX_DECODE_THREADS`], so memory stays bounded by `items`."]
pub(crate) fn map_in_order<T: Send, U: Send>(
    items: Vec<T>,
    work: impl Fn(T) -> U + Sync,
) -> Result<Vec<U>, ProjectionError> {
    let threads = std::thread::available_parallelism()
        .map_or(1, std::num::NonZeroUsize::get)
        .min(MAX_DECODE_THREADS);
    if threads < 2 || items.len() < MIN_PARALLEL_ITEMS {
        return Ok(items.into_iter().map(work).collect());
    }
    let chunk = items.len().div_ceil(threads);
    let mut chunks = Vec::with_capacity(threads);
    let mut rest = items.into_iter();
    loop {
        let next = rest.by_ref().take(chunk).collect::<Vec<_>>();
        if next.is_empty() {
            break;
        }
        chunks.push(next);
    }
    let work = &work;
    std::thread::scope(|scope| {
        let mut handles = Vec::with_capacity(chunks.len());
        for items in chunks {
            handles.push(
                std::thread::Builder::new()
                    .name("clams-decode".to_owned())
                    .spawn_scoped(scope, move || {
                        items.into_iter().map(work).collect::<Vec<_>>()
                    })
                    .map_err(ProjectionError::invalid_because(
                        "a record decoding thread could not start",
                    ))?,
            );
        }
        let mut results = Vec::new();
        for handle in handles {
            match handle.join() {
                Ok(decoded) => results.extend(decoded),
                Err(payload) => std::panic::resume_unwind(payload),
            }
        }
        Ok(results)
    })
}

#[doc = r" Calls `visit` with each stored record of `kind` that `rows` selects, in provider-id order, after"]
#[doc = r" `decode` has run on a page of them in parallel."]
pub(in crate::connections) fn visit_pages<R: Send>(
    store: &SqliteStore,
    connection_id: ConnectionId,
    kind: LndRecordKind,
    rows: Rows,
    decode: impl Fn(StoredLndRecord) -> Result<R, ProjectionError> + Sync,
    mut visit: impl FnMut(R) -> Result<(), ProjectionError>,
) -> Result<(), ProjectionError> {
    let mut after: Option<Vec<u8>> = None;
    loop {
        let page = match rows {
            Rows::All => store.lnd_records_page(connection_id, kind, after.as_deref(), PAGE_ROWS),
            Rows::Unlinked => {
                store.lnd_unlinked_records_page(connection_id, kind, after.as_deref(), PAGE_ROWS)
            }
        }
        .map_err(ProjectionError::SourceStorage)?;
        let Some(last) = page.last() else {
            return Ok(());
        };
        after = Some(last.provider_id.clone());
        for decoded in map_in_order(page, &decode)? {
            visit(decoded?)?;
        }
    }
}

#[doc = r" Reads the stored records with these provider ids and decodes them in parallel, in input order."]
pub(in crate::connections) fn read_records<R: Send>(
    store: &SqliteStore,
    connection_id: ConnectionId,
    kind: LndRecordKind,
    provider_ids: &[Vec<u8>],
    decode: impl Fn(StoredLndRecord) -> Result<R, ProjectionError> + Sync,
) -> Result<Vec<Option<R>>, ProjectionError> {
    let mut stored = Vec::with_capacity(provider_ids.len());
    for provider_id in provider_ids {
        stored.push(
            store
                .lnd_record(connection_id, kind, provider_id)
                .map_err(ProjectionError::SourceStorage)?,
        );
    }
    map_in_order(stored, |stored| stored.map(&decode).transpose())?
        .into_iter()
        .collect()
}
