#![doc = r" Root-safe bounded access to one active immutable `SQLite` journal generation."]

use clams_journal::JournalOrigin;
use clams_ledger::JournalId;
use clams_storage_sqlite::SqliteJournalRead;
use clams_storage_sqlite::api::StorageError;
use clams_storage_sqlite::api::journal::{
    FlowTransferInputs, JournalBatchItem, JournalConnectionMetadata, JournalCountSummary,
    JournalEvent, JournalMovement, JournalPageQuery, JournalPostingPage, JournalReadLimits,
    JournalReportMetadata, JournalReportPage, JournalReportQuery, JournalWindow,
    JournalWindowCounts, TransferCounterpart,
};
use thiserror::Error;

use crate::{CancellationToken, EngineRead, ProjectionError};

pub use clams_storage_sqlite::ActivitySpan;
pub use clams_storage_sqlite::api::journal::JournalEventPage as EngineJournalPage;

#[doc = r" Selection or concrete storage failure while reading an active journal generation."]
#[non_exhaustive]
#[derive(Debug, Error)]
pub enum JournalReadError {
    #[doc = r" The active generation was absent, stale, or had invalid publication evidence."]
    #[error(transparent)]
    Selection(#[from] ProjectionError),
    #[doc = r" The root view, attached generation, query, cursor, or live overlay failed."]
    #[error(transparent)]
    Storage(#[from] StorageError),
}

#[doc = r" Bounded reader for an active generation and one repeatable live-metadata view."]
#[doc = r""]
#[doc = r" The concrete reader borrows the existing [`EngineRead`] `SQLite` transaction,"]
#[doc = r" so generation selection, filters, returned metadata, and counts observe the"]
#[doc = r" same root state. Dropping the `EngineRead` drops this reader first and releases"]
#[doc = r" the root WAL snapshot."]
pub struct EngineJournalRead<'read> {
    view: &'read clams_storage_sqlite::SqliteReadView,
    reader: SqliteJournalRead<'read>,
    limits: JournalReadLimits,
}

impl<'read> EngineJournalRead<'read> {
    pub(crate) fn open(
        read: &'read EngineRead<'_>,
        read_limits: JournalReadLimits,
    ) -> Result<Self, JournalReadError> {
        read_limits.validate().map_err(|error| {
            StorageError::InvalidInput(format!("invalid journal read limits: {error}"))
        })?;
        crate::Engine::select_active_generation_from_read(
            read.view(),
            &CancellationToken::default(),
        )?;
        let reader = read.view().open_journals(read_limits)?;
        Ok(Self {
            reader,
            view: read.view(),
            limits: read_limits,
        })
    }

    pub(crate) fn open_raw(
        read: &'read EngineRead<'_>,
        read_limits: JournalReadLimits,
    ) -> Result<Self, JournalReadError> {
        read_limits.validate().map_err(|error| {
            StorageError::InvalidInput(format!("invalid journal read limits: {error}"))
        })?;
        let reader = read.view().open_journals_raw(read_limits)?;
        Ok(Self {
            reader,
            view: read.view(),
            limits: read_limits,
        })
    }

    #[doc = r" Returns the earliest and latest published journal timestamps, or none when empty."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns storage or decoding errors."]
    pub fn activity_span(&self) -> Result<Option<ActivitySpan>, JournalReadError> {
        self.reader.activity_span().map_err(Into::into)
    }

    #[doc = r" Looks up one whole journal and its live metadata."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns a decoding, configured read-limit, or backend error while hydrating the journal and live metadata."]
    pub fn get(&self, id: &JournalId) -> Result<Option<JournalEvent>, JournalReadError> {
        self.reader.get(id).map_err(Into::into)
    }

    #[doc = r" Looks up paired transfer counterparts for one journal across user links, Lightning hashes and link keys."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns storage or decoding errors."]
    pub fn transfer_counterparts(
        &self,
        id: &JournalId,
    ) -> Result<Vec<TransferCounterpart>, JournalReadError> {
        self.reader.transfer_counterparts(id).map_err(Into::into)
    }

    pub(crate) fn flow_transfer_inputs(
        &self,
        window: &JournalWindow,
        owned_assets: &std::collections::BTreeSet<clams_ledger::AccountId>,
    ) -> Result<FlowTransferInputs, JournalReadError> {
        self.reader
            .flow_transfer_inputs(window, owned_assets)
            .map_err(Into::into)
    }

    pub(crate) fn lightning_unit(
        &self,
        id: &JournalId,
    ) -> Result<Vec<JournalEvent>, JournalReadError> {
        self.reader.lightning_unit(id).map_err(Into::into)
    }

    pub(crate) fn lightning_unit_peers<'page>(
        &self,
        page: &'page [JournalEvent],
        bitcoin_asset: clams_ledger::AssetId,
    ) -> Result<LightningUnitPeers<'page>, JournalReadError> {
        let max_batch = usize::try_from(self.limits.max_journals).unwrap_or(usize::MAX);
        LightningUnitPeers::load(&self.reader, page, bitcoin_asset, max_batch)
    }

    #[doc = r" Looks up an ID batch while preserving request order, duplicates, and misses."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns an invalid batch size, stored-data decoding, or backend error."]
    pub fn get_many(&self, ids: &[JournalId]) -> Result<Vec<JournalBatchItem>, JournalReadError> {
        self.reader.get_many(ids).map_err(Into::into)
    }

    #[doc = r" Looks up every journal produced by one canonical event in stable journal-ID order."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns an invalid origin, result-limit, stored-data decoding, or backend error."]
    pub fn journals_by_origin(
        &self,
        origin: &JournalOrigin,
    ) -> Result<Vec<JournalEvent>, JournalReadError> {
        self.reader.journals_by_origin(origin).map_err(Into::into)
    }

    #[doc = r" Returns the durable catalogue snapshot required to report this generation."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns an error if the generation catalogue cannot be read or its stored data is invalid."]
    pub fn generation_report_metadata(&self) -> Result<JournalReportMetadata, JournalReadError> {
        let mut metadata = self.reader.report_metadata()?;
        self.attach_networks(&mut metadata.connections)?;
        Ok(metadata)
    }

    #[doc = r" Returns only connection metadata, without loading unrelated chart or asset display facts."]
    #[doc = r" # Errors"]
    #[doc = r" Returns generation metadata limits or retained source decoding errors."]
    pub fn generation_connection_metadata(
        &self,
    ) -> Result<Vec<JournalConnectionMetadata>, JournalReadError> {
        let mut connections = self.reader.report_connection_metadata()?;
        self.attach_networks(&mut connections)?;
        Ok(connections)
    }

    fn attach_networks(
        &self,
        connections: &mut [JournalConnectionMetadata],
    ) -> Result<(), JournalReadError> {
        for connection in connections {
            if connection.network.is_none()
                && let Some(archive) = self.view.first_statement_archive(connection.id)?
            {
                connection.network = crate::projection::policy_network(
                    &archive.archive.source,
                    &archive.archive.policy_binding,
                )?;
            }
        }
        Ok(())
    }

    #[doc = r" Constructs complete report-projector metadata for this generation."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns an error for unreadable catalogue data, invalid labels/precision, or duplicate metadata identities."]
    pub fn report_metadata(&self) -> Result<clams_reports::ReportMetadata, JournalReadError> {
        let metadata = self.generation_report_metadata()?;
        let accounts = metadata
            .accounts
            .into_iter()
            .map(|value| clams_reports::AccountMetadata::try_new(value.id, &value.label))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| report_metadata_corruption(&error))?;
        let assets = metadata
            .assets
            .into_iter()
            .map(|value| {
                clams_reports::AssetMetadata::try_new(
                    value.id,
                    &value.code,
                    &value.unit,
                    value.precision,
                )
            })
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| report_metadata_corruption(&error))?;
        let connections = metadata
            .connections
            .into_iter()
            .map(|value| {
                clams_reports::ConnectionMetadata::try_new_with_deleted(
                    value.id,
                    &value.label,
                    value.lifecycle == crate::RecordLifecycle::Deleted,
                )
                .and_then(|connection| connection.with_network(value.network.as_deref()))
            })
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| report_metadata_corruption(&error))?;
        clams_reports::ReportMetadata::try_new(accounts, assets, connections)
            .map(|report| report.with_instrument_labels(metadata.instrument_labels))
            .map_err(|error| report_metadata_corruption(&error))
    }

    #[doc = r" Reads one filled browser-order page up to the configured journal count."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid query/cursor, stored-data decoding, or backend errors."]
    pub fn page(&self, query: &JournalPageQuery) -> Result<EngineJournalPage, JournalReadError> {
        self.reader.page(query).map_err(Into::into)
    }

    #[doc = r" Returns exact distinct and grouped counts for a cursor-free query."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid filters, an unsupported cursor, stored-data decoding, or backend errors."]
    pub fn counts(
        &self,
        query: &JournalPageQuery,
    ) -> Result<JournalCountSummary, JournalReadError> {
        self.reader.counts(query).map_err(Into::into)
    }

    #[doc = r" Reads a narrow whole-journal-bounded posting page for exact report calculations."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid query/cursor, page-limit, stored-data decoding, or backend errors."]
    pub fn posting_page(
        &self,
        query: &JournalPageQuery,
    ) -> Result<JournalPostingPage, JournalReadError> {
        self.reader.posting_page(query).map_err(Into::into)
    }

    #[doc = r" Counts the journals of an inclusive time window and the live metadata exclusions among them."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns a backend error while counting."]
    pub fn window_counts(
        &self,
        window: &JournalWindow,
    ) -> Result<JournalWindowCounts, JournalReadError> {
        self.reader.window_counts(window).map_err(Into::into)
    }

    #[doc = r" Sums the effective postings of the non-excluded journals of a window by account, asset,"]
    #[doc = r" connection and side in one scan, without reading whole journals."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns corrupt posting data, a sum outside the decimal range or a"]
    #[doc = r" backend error."]
    pub fn window_movements(
        &self,
        window: &JournalWindow,
    ) -> Result<Vec<JournalMovement>, JournalReadError> {
        self.reader.window_movements(window).map_err(Into::into)
    }

    pub(crate) fn window_buckets(
        &self,
        cutoffs: &[clams_ledger::Timestamp],
    ) -> Result<Vec<Vec<JournalMovement>>, JournalReadError> {
        self.reader.window_buckets(cutoffs).map_err(Into::into)
    }

    #[doc = r" Reads whole journals in the `(timestamp, journal_id)` order required by report projectors."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid query/cursor, report-page limits, stored-data decoding, or backend errors."]
    pub fn report_page(
        &self,
        query: &JournalReportQuery,
    ) -> Result<JournalReportPage, JournalReadError> {
        self.reader.report_page(query).map_err(Into::into)
    }
}

fn report_metadata_corruption(error: &clams_reports::MetadataError) -> JournalReadError {
    StorageError::Corruption(format!("invalid durable journal report metadata: {error}")).into()
}

#[doc = r" Payment-hash unit peers prefetched once per report page, reusing in-page events without re-reading them."]
pub(crate) struct LightningUnitPeers<'a> {
    units: std::collections::HashMap<JournalId, Vec<JournalId>>,
    page: &'a [JournalEvent],
    index: std::collections::HashMap<&'a JournalId, usize>,
    extra: std::collections::HashMap<JournalId, JournalEvent>,
}

impl<'a> LightningUnitPeers<'a> {
    pub(crate) fn load(
        reader: &clams_storage_sqlite::SqliteJournalRead<'_>,
        page: &'a [JournalEvent],
        bitcoin_asset: clams_ledger::AssetId,
        max_batch: usize,
    ) -> Result<Self, JournalReadError> {
        let clearing = clams_chart::StandardAccount::Asset(
            clams_chart::AssetAccount::InternalTransferClearing,
        )
        .id();
        let mut index = std::collections::HashMap::with_capacity(page.len());
        let mut clearing_ids = Vec::new();
        for (pos, event) in page.iter().enumerate() {
            index.insert(event.journal.id(), pos);
            let touches = event.journal.postings().iter().any(|posting| {
                posting.asset_id() == bitcoin_asset && posting.account_id() == clearing
            });
            if touches
                || !event.linked_accounts.is_empty()
                || !event.custody_accounts.is_empty()
                || !event.metadata.account_adjustments.is_empty()
            {
                clearing_ids.push(event.journal.id().clone());
            }
        }
        if clearing_ids.is_empty() {
            return Ok(Self {
                units: std::collections::HashMap::new(),
                page,
                index,
                extra: std::collections::HashMap::new(),
            });
        }
        let units = reader.lightning_unit_ids_many(&clearing_ids)?;
        let mut missing = Vec::new();
        for peer_ids in units.values() {
            for peer_id in peer_ids {
                if !index.contains_key(peer_id) {
                    missing.push(peer_id.clone());
                }
            }
        }
        missing.sort();
        missing.dedup();
        let mut extra = std::collections::HashMap::with_capacity(missing.len());
        for chunk in missing.chunks(max_batch.max(1)) {
            for item in reader.get_many(chunk)? {
                if let Some(event) = item.event {
                    extra.insert(item.requested_id, event);
                }
            }
        }
        Ok(Self {
            units,
            page,
            index,
            extra,
        })
    }

    pub(crate) fn unit_ids(&self, id: &JournalId) -> Option<&[JournalId]> {
        self.units.get(id).map(Vec::as_slice)
    }

    pub(crate) fn peer(&self, id: &JournalId) -> Option<&JournalEvent> {
        if let Some(&pos) = self.index.get(id) {
            return self.page.get(pos);
        }
        self.extra.get(id)
    }
}
