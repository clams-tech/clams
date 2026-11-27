#![doc = "Reads of statement archive metadata and retained policy."]

use crate::{EngineRead, JournalReadError};
use clams_journal::statement::{StatementArchiveRecord, StatementEventRecord};
use clams_ledger::ConnectionId;
use clams_storage_sqlite::api::statement::StatementCursor;
use clams_storage_sqlite::api::{Page, PageLimit, StorageError};

impl EngineRead<'_> {
    #[doc = r" The Bitcoin network a connection's earlier statement imports bound, or `None` before"]
    #[doc = r" its first import."]
    #[doc = r""]
    #[doc = r" A Custom connection keeps the network of its first import; River and Phoenix connections"]
    #[doc = r" keep the network of their first statement file. A later import on another network is"]
    #[doc = r" rejected, so this is the network the next import must use."]
    #[doc = r" # Errors"]
    #[doc = r" Returns malformed retained state or storage errors."]
    pub fn statement_network(
        &self,
        connection: ConnectionId,
    ) -> Result<Option<bitcoin::Network>, JournalReadError> {
        if let Some(network) = self.engine().store.custom_import_network(connection)? {
            return Ok(Some(network));
        }
        let Some(archive) = self.view().first_statement_archive(connection)? else {
            return Ok(None);
        };
        let network = crate::projection::policy_network(
            &archive.archive.source,
            &archive.archive.policy_binding,
        )?;
        Ok(network
            .map(|text| {
                text.parse().map_err(StorageError::corrupt_because(
                    "retained statement network is malformed",
                ))
            })
            .transpose()?)
    }
    #[doc = r" Reads file metadata and the exact retained application policy."]
    #[doc = r" # Errors"]
    #[doc = r" Returns malformed retained state or storage errors."]
    pub fn statement_archive(
        &self,
        id: &str,
    ) -> Result<Option<StatementArchiveRecord>, StorageError> {
        self.view().statement_archive(id)
    }
    #[doc = r" Reads the exact original bytes of an imported file."]
    #[doc = r" # Errors"]
    #[doc = r" Returns malformed retained state or storage errors."]
    pub fn statement_original(&self, id: &str) -> Result<Option<Vec<u8>>, StorageError> {
        self.view().statement_original(id)
    }
    #[doc = r" Reads the current interpreted statement event."]
    #[doc = r" # Errors"]
    #[doc = r" Returns malformed retained state or storage errors."]
    pub fn statement_event(&self, id: &str) -> Result<Option<StatementEventRecord>, StorageError> {
        self.view().statement_event(id)
    }
    #[doc = r" Pages current events in a bounded repeatable view."]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid cursor, bound, or storage errors."]
    pub fn statement_events(
        &self,
        cursor: Option<&StatementCursor>,
        limit: PageLimit,
    ) -> Result<Page<StatementEventRecord, StatementCursor>, StorageError> {
        self.view().statement_events(cursor, limit)
    }
    #[doc = r" Pages immutable historical revisions of an event, earliest revision first."]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid cursor, bound, or storage errors."]
    pub fn statement_event_history(
        &self,
        id: &str,
        cursor: Option<&StatementCursor>,
        limit: PageLimit,
    ) -> Result<Page<StatementEventRecord, StatementCursor>, StorageError> {
        self.view().statement_event_history(id, cursor, limit)
    }
}
