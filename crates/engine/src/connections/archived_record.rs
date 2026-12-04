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

const PAGE_ROWS: usize = 4_000;

const MAX_DECODE_THREADS: usize = 8;

const MIN_PARALLEL_ITEMS: usize = 32;

fn chunk_queue<T>(items: Vec<T>, threads: usize) -> std::collections::VecDeque<(usize, Vec<T>)> {
    let chunk = items.len().div_ceil(threads);
    let mut chunks = std::collections::VecDeque::with_capacity(threads);
    let mut rest = items.into_iter();
    let mut index = 0_usize;
    loop {
        let next = rest.by_ref().take(chunk).collect::<Vec<_>>();
        if next.is_empty() {
            return chunks;
        }
        chunks.push_back((index, next));
        index = index.saturating_add(1);
    }
}

fn drain_chunks<T, U>(
    queue: &std::sync::Mutex<std::collections::VecDeque<(usize, Vec<T>)>>,
    work: &(impl Fn(T) -> U + Sync),
) -> Vec<(usize, Vec<U>)> {
    let mut done = Vec::new();
    loop {
        let next = match queue.lock() {
            Ok(mut guard) => guard.pop_front(),
            Err(poisoned) => poisoned.into_inner().pop_front(),
        };
        let Some((slot, batch)) = next else {
            return done;
        };
        done.push((slot, batch.into_iter().map(work).collect()));
    }
}

fn place_parts<U>(ordered: &mut [Option<Vec<U>>], parts: Vec<(usize, Vec<U>)>) {
    for (slot, values) in parts {
        if let Some(cell) = ordered.get_mut(slot) {
            *cell = Some(values);
        }
    }
}

#[doc = r" Applies `work` to every item in parallel, preserving input order and falling back inline if thread creation fails."]
pub(crate) fn par_map_in_order<T: Send, U: Send>(
    items: Vec<T>,
    work: impl Fn(T) -> U + Sync,
) -> Vec<U> {
    let threads = std::thread::available_parallelism()
        .map_or(1, std::num::NonZeroUsize::get)
        .min(MAX_DECODE_THREADS);
    if threads < 2 || items.len() < MIN_PARALLEL_ITEMS {
        return items.into_iter().map(work).collect();
    }
    let total = items.len();
    let chunks = chunk_queue(items, threads);
    let chunk_count = chunks.len();
    let queue = std::sync::Mutex::new(chunks);
    let work = &work;
    let mut ordered: Vec<Option<Vec<U>>> = (0..chunk_count).map(|_| None).collect();
    std::thread::scope(|scope| {
        let worker_count = chunk_count.saturating_sub(1);
        let mut handles = Vec::with_capacity(worker_count);
        for _ in 0..worker_count {
            let queue = &queue;
            match std::thread::Builder::new()
                .name("clams-decode".to_owned())
                .spawn_scoped(scope, move || drain_chunks(queue, work))
            {
                Ok(handle) => handles.push(handle),
                Err(error) => {
                    tracing::warn!(error = %error, "decode thread spawn failed");
                    break;
                }
            }
        }
        place_parts(&mut ordered, drain_chunks(&queue, work));
        for handle in handles {
            match handle.join() {
                Ok(parts) => place_parts(&mut ordered, parts),
                Err(payload) => std::panic::resume_unwind(payload),
            }
        }
    });
    let mut out = Vec::with_capacity(total);
    for part in ordered.into_iter().flatten() {
        out.extend(part);
    }
    out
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
        for decoded in par_map_in_order(page, &decode) {
            visit(decoded?)?;
        }
    }
}

#[doc = r" Reads the stored records with these provider ids in batched queries and decodes them in parallel, in input order."]
pub(in crate::connections) fn read_records<R: Send>(
    store: &SqliteStore,
    connection_id: ConnectionId,
    kind: LndRecordKind,
    provider_ids: &[Vec<u8>],
    decode: impl Fn(StoredLndRecord) -> Result<R, ProjectionError> + Sync,
) -> Result<Vec<Option<R>>, ProjectionError> {
    let refs: Vec<&[u8]> = provider_ids.iter().map(Vec::as_slice).collect();
    let fetched = store
        .lnd_records_by_ids(connection_id, kind, &refs)
        .map_err(ProjectionError::SourceStorage)?;
    let mut by_id: std::collections::HashMap<Vec<u8>, StoredLndRecord> = fetched
        .into_iter()
        .map(|record| (record.provider_id.clone(), record))
        .collect();
    let mut remaining: std::collections::HashMap<&[u8], usize> =
        std::collections::HashMap::with_capacity(provider_ids.len());
    for id in provider_ids {
        let count = remaining.entry(id.as_slice()).or_insert(0);
        *count = count.saturating_add(1);
    }
    let mut stored = Vec::with_capacity(provider_ids.len());
    for provider_id in provider_ids {
        let record = match remaining.get_mut(provider_id.as_slice()) {
            Some(count) if *count > 1 => {
                *count = count.saturating_sub(1);
                by_id.get(provider_id).cloned()
            }
            _ => by_id.remove(provider_id),
        };
        stored.push(record);
    }
    par_map_in_order(stored, |stored| stored.map(&decode).transpose())
        .into_iter()
        .collect()
}
