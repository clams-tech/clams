#![doc = r" Bounded reads over the active journal generation: pages, counts, lookups and report metadata."]

use crate::api::StorageError;
use crate::api::catalogue::{AccountRecord, AssetRecord, ConnectionConfigurationRecord};
use crate::api::journal::{
    JournalAccountMetadata, JournalAssetMetadata, JournalConnectionMetadata, JournalCountSummary,
    JournalEvent, JournalEventPage, JournalPageCursor, JournalPageOrder, JournalPageQuery,
    JournalPostingPage, JournalReadLimits, JournalReportCursor, JournalReportMetadata,
    JournalReportQuery, JournalWindowCounts,
};
use clams_ledger::{AccountId, AssetId, ConnectionId, JournalId};
use rusqlite::{params, params_from_iter, types::Value};
use sha2::{Digest as _, Sha256};

use crate::SqliteReadView;
use crate::codec::{account_blob, asset_blob, connection_blob, map_sql_error};

fn checked_u64_length(value: usize, operation: &'static str) -> Result<u64, StorageError> {
    u64::try_from(value).map_err(|error| StorageError::backend(operation, error))
}

fn checked_usize(value: u64, operation: &'static str) -> Result<usize, StorageError> {
    usize::try_from(value).map_err(|error| StorageError::backend(operation, error))
}

#[doc = r" The current journals joined to a captured root metadata view."]
pub struct SqliteJournalRead<'view> {
    view: &'view SqliteReadView,
    generation: clams_ledger::Generation,
    limits: JournalReadLimits,
    raw_source: bool,
}

impl SqliteReadView {
    #[doc = r" Opens the current journals for this root snapshot."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns an error for invalid limits, no published generation, invalid account"]
    #[doc = r" adjustments, or SQLite failures."]
    pub fn open_journals(
        &self,
        limits: JournalReadLimits,
    ) -> Result<SqliteJournalRead<'_>, StorageError> {
        self.open_journals_mode(limits, true)
    }

    #[doc = r" Opens source journal facts even when a saved account override is stale."]
    #[doc = r" These events retain live metadata, which must not be used for effective reporting."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid-limit, no-generation, corruption or adapter failures."]
    pub fn open_journals_raw(
        &self,
        limits: JournalReadLimits,
    ) -> Result<SqliteJournalRead<'_>, StorageError> {
        self.open_journals_mode(limits, false)
    }

    fn open_journals_mode(
        &self,
        limits: JournalReadLimits,
        validate_overrides: bool,
    ) -> Result<SqliteJournalRead<'_>, StorageError> {
        let limits = limits.validate().map_err(artifact_error)?;
        let generation = self
            .active_generation()?
            .ok_or_else(|| {
                StorageError::MissingDependency("published journal generation".to_owned())
            })?
            .generation;
        Ok(SqliteJournalRead {
            view: self,
            generation,
            limits,
            raw_source: !validate_overrides,
        })
    }
}

#[derive(Clone)]
struct Candidate {
    key: i64,
    id: String,
    event_id: clams_source::EventId,
    canonical_kind: String,
    seconds: i64,
    nanos: u32,
    kind: String,
    rows: u64,
    details: clams_journal::JournalSourceDetails,
}

struct SelectedJournal {
    candidate: Candidate,
    metadata: crate::api::event_metadata::EventMetadata,
}
struct SelectedPage {
    items: Vec<SelectedJournal>,
    next: Option<JournalPageCursor>,
    returned_rows: u64,
}


mod activity;
pub use activity::ActivitySpan;
mod adjustments;
mod bitcoin_order;
mod candidates;
mod channel_facts;
mod counterparts;
mod cursors;
mod flows;
mod lightning_unit;
pub use channel_facts::{JournalChannelFacts, LightningChannel};
mod links;
mod lookup;
mod metadata;
pub(crate) use metadata::connections::connection_network;
mod instruments;
mod metadata_decode;
mod movements;
mod pages;
mod posting_projection;
mod postings;
mod reports;
mod selection;
use metadata_decode::{
    decode_account_id, decode_asset_id, decode_connection_id, enforce_metadata_id_bound,
    load_account_catalogue_records, load_asset_catalogue_records,
    load_connection_catalogue_records,
};
mod candidate_decode;
use candidate_decode::read_candidates;
mod query_identity;
pub(crate) use query_identity::{add_amount_clause, add_kind_clauses};
use query_identity::{add_asset_membership_clause, add_time_window_clauses, query_digest};
mod errors;
use errors::{artifact_error, limit};
