#![doc = "`EngineRead`: one repeatable committed read view tied to the engine root lease."]

use clams_ledger::ConnectionId;
use clams_storage_sqlite::SqliteReadView;
use clams_storage_sqlite::api::journal::JournalReadLimits;
use clams_storage_sqlite::api::{
    ConnectionCursor, ConnectionRecord, Page, PageLimit, PublishedGeneration, RootInfo,
    SettingRecord, StorageError,
};

use crate::{
    CancellationToken, Engine, EngineJournalRead, ProjectionError, journal_read::JournalReadError,
};

#[doc = r" Policy controlling whether read reports reject or accept a stale published journal generation."]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StalePolicy {
    #[doc = r" Reject reads when the published journal generation is stale."]
    #[default]
    Reject,
    #[doc = r" Permit read-only inspection of the last published generation even when stale."]
    Allow,
}

#[doc = r" One repeatable committed view tied to the lifetime of its engine root lease."]
#[doc = r""]
#[doc = r" Related calls through this value observe the same database revision. Holding"]
#[doc = r" the engine borrow also keeps the root's shared process lease alive."]
pub struct EngineRead<'engine> {
    view: SqliteReadView,
    engine: &'engine Engine,
    stale_policy: StalePolicy,
}

impl<'engine> EngineRead<'engine> {
    pub(crate) const fn new(
        view: SqliteReadView,
        engine: &'engine Engine,
        stale_policy: StalePolicy,
    ) -> Self {
        Self {
            view,
            engine,
            stale_policy,
        }
    }

    #[doc = r" Returns the active stale-generation policy for this read view."]
    #[must_use]
    pub const fn stale_policy(&self) -> StalePolicy {
        self.stale_policy
    }

    #[doc = r" Returns a copy of this read view using `policy` for stale-generation checks."]
    #[must_use]
    pub const fn with_stale_policy(mut self, policy: StalePolicy) -> Self {
        self.stale_policy = policy;
        self
    }

    #[doc = r" Returns whether the active published journal generation is stale relative to current data."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns backend storage errors."]
    pub fn is_active_generation_stale(&self) -> Result<bool, StorageError> {
        let Some(active) = self.view.active_generation()? else {
            return Ok(false);
        };
        let root = self.view.root_info()?;
        crate::projection::dirty::generation_is_stale(&self.view, &active, &root)
    }

    pub(crate) fn select_active_generation(
        &self,
        cancellation: &CancellationToken,
    ) -> Result<PublishedGeneration, ProjectionError> {
        Engine::select_generation_from_read(self.view(), self.stale_policy, cancellation)
    }

    pub(crate) const fn view(&self) -> &SqliteReadView {
        &self.view
    }

    pub(crate) const fn engine(&self) -> &'engine Engine {
        self.engine
    }

    #[doc = r" Returns a connection's archive revision, advanced by every stored checkpoint."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Reports a missing dependency for an unknown connection and storage errors otherwise."]
    pub fn connection_data_revision(
        &self,
        connection: clams_ledger::ConnectionId,
    ) -> Result<u64, StorageError> {
        self.view.connection_data_revision(connection)
    }

    #[doc = r" Opens the current journals from this committed database view."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid read limits, absent or stale publication evidence, or backend errors."]
    pub fn journals(
        &self,
        read_limits: JournalReadLimits,
    ) -> Result<EngineJournalRead<'_>, JournalReadError> {
        EngineJournalRead::open(self, read_limits)
    }

    #[doc = r" Returns the root identity and revisions represented by this view."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns malformed stored root metadata or backend errors."]
    pub fn root_info(&self) -> Result<RootInfo, StorageError> {
        self.view.root_info()
    }

    #[doc = r" Looks up one connection, including a deleted connection."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns malformed stored connection data or backend errors."]
    pub fn connection(
        &self,
        connection_id: ConnectionId,
    ) -> Result<Option<ConnectionRecord>, StorageError> {
        self.view.connection(connection_id)
    }

    #[doc = r" Lists connections in stable identity order."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid request, cursor, budget, stored-data decoding, or backend errors"]
    #[doc = r" reported by the underlying snapshot read."]
    pub fn connections(
        &self,
        cursor: Option<&ConnectionCursor>,
        limit: PageLimit,
    ) -> Result<Page<ConnectionRecord, ConnectionCursor>, StorageError> {
        self.view.connections(cursor, limit)
    }

    #[doc = r" Reads one stored setting by exact key from this committed view."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects an empty key or returns decoding and backend errors."]
    pub fn setting(&self, key: &str) -> Result<Option<SettingRecord>, StorageError> {
        self.view.setting(key)
    }

    #[doc = r" Lists all stored settings ordered by key from this committed view."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns decoding or backend errors."]
    pub fn setting_records(&self) -> Result<Vec<SettingRecord>, StorageError> {
        self.view.settings()
    }

    #[doc = r" Returns the active immutable journal generation."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns malformed stored publication evidence or backend errors."]
    pub fn active_generation(&self) -> Result<Option<PublishedGeneration>, StorageError> {
        self.view.active_generation()
    }

    #[doc = r" Returns the active journal generation when one is published and fresh."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns a missing or stale journal generation error, or a storage failure."]
    pub fn fresh_generation(&self) -> Result<PublishedGeneration, ProjectionError> {
        self.select_active_generation(&CancellationToken::default())
    }

    #[doc = r" Returns whether `connection_id` already stores mapped Lightning CSV records."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns backend storage errors."]
    pub fn has_lightning_csv_records(
        &self,
        connection_id: ConnectionId,
    ) -> Result<bool, StorageError> {
        self.view.has_lightning_csv_records(connection_id)
    }

    #[doc = r" Returns whether `connection_id` already stores native LND or Core Lightning archive records."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns backend storage errors."]
    pub fn has_node_archive_records(
        &self,
        connection_id: ConnectionId,
    ) -> Result<bool, StorageError> {
        self.view.has_node_archive_records(connection_id)
    }

    #[doc = r" Returns the Bitcoin network bound to `connection_id` in the connections catalogue, if any."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns backend storage errors."]
    pub fn stored_bitcoin_network(
        &self,
        connection_id: ConnectionId,
    ) -> Result<Option<bitcoin::Network>, StorageError> {
        self.view.stored_bitcoin_network(connection_id)
    }
}
