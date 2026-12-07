#![doc = "Engine accessors for root path, manifest, read views and concurrent reader handles."]

use super::{
    ConnectionCursor, ConnectionRecord, Engine, EngineError, EngineKind, EngineRead, EngineReader,
    Page, PageLimit, Path, RootInfo, StorageError,
};

impl Engine {
    #[doc = r" Returns the canonical local-root path."]
    #[must_use]
    pub fn root_path(&self) -> &Path {
        self.root.path()
    }

    #[doc = r" Returns the durable root selector used for inspection and diagnostics."]
    #[must_use]
    pub fn root_manifest(&self) -> &crate::RootManifest {
        self.root.manifest()
    }

    #[doc = r" Returns the physical engine used by this root."]
    #[must_use]
    pub const fn engine_kind(&self) -> EngineKind {
        EngineKind::Sqlite
    }

    #[doc = r" Starts one repeatable committed read view under this root's process lease."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns a storage error if the snapshot cannot be opened."]
    #[doc = r" Sets the default stale-generation policy inherited by subsequent [`Self::read`] handles."]
    pub fn set_stale_policy(&mut self, policy: crate::StalePolicy) {
        self.stale_policy = policy;
    }

    #[doc = r" Opens one repeatable committed read view over the engine database."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns backend storage errors."]
    pub fn read(&self) -> Result<EngineRead<'_>, StorageError> {
        Ok(EngineRead::new(
            self.store.read_view()?,
            self,
            self.stale_policy,
        ))
    }

    #[doc = r" Returns a cloneable, `Send + Sync` read handle sharing this root's process lease."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns an adapter error if the backing store cannot open a read handle."]
    pub fn reader(&self) -> Result<EngineReader, EngineError> {
        EngineReader::open(
            std::sync::Arc::clone(&self.root),
            self.sqlite,
            self.seams.clone(),
        )
    }

    #[doc = r" Reads one filled journal page in a bounded request snapshot."]
    #[doc = r""]
    #[doc = r" The returned cursor is bound to the immutable journal generation and journal-metadata"]
    #[doc = r" revision. A later service call may therefore open a fresh request snapshot and continue"]
    #[doc = r" after unrelated source or catalogue writes without retaining a long-lived WAL reader."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns an active-generation selection, query, cursor, limit, or storage error."]
    pub fn journal_page(
        &self,
        read_limits: crate::api::journal::JournalReadLimits,
        query: &crate::api::journal::JournalPageQuery,
    ) -> Result<crate::EngineJournalPage, crate::JournalReadError> {
        self.read()?.journals(read_limits)?.page(query)
    }

    #[doc = r" Inspects current root revisions through the selected adapter."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns a storage error if the adapter cannot produce a consistent view."]
    pub fn root_info(&self) -> Result<RootInfo, StorageError> {
        self.store.root_info()
    }

    #[doc = r" Returns one bounded, revision-bound connection page."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns explicit invalid-cursor, limit, corruption, or backend errors."]
    pub fn connections(
        &self,
        cursor: Option<&ConnectionCursor>,
        limit: PageLimit,
    ) -> Result<Page<ConnectionRecord, ConnectionCursor>, StorageError> {
        self.read()?.connections(cursor, limit)
    }
}
