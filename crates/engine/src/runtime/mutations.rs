#![doc = "Engine connection mutations: creating and changing connections with revision results."]

use super::{
    ConnectionId, Engine, IntegrityReport, PreparedConnection, PublishedGeneration, Revision,
    StorageError,
};

impl Engine {
    #[doc = r" Creates a connection with a never-reused initial generation and returns the new root revision."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns typed storage validation, conflict, or backend errors."]
    pub fn create_connection(
        &mut self,
        connection: &PreparedConnection,
    ) -> Result<Revision, StorageError> {
        self.store.create_connection(connection)
    }

    #[doc = r" Applies one bounded set of typed live event metadata."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns validation, limit, or adapter errors without"]
    #[doc = r" partially applying the replacement set."]
    pub fn apply_event_metadata(
        &mut self,
        changes: &clams_storage_sqlite::api::event_metadata::PreparedEventMetadataChangeSet,
    ) -> Result<Revision, StorageError> {
        self.store.apply_event_metadata(changes)
    }

    #[doc = r" Returns the active published projection, including its immutable artifact."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns a storage read error."]
    pub fn active_generation(&self) -> Result<Option<PublishedGeneration>, StorageError> {
        self.read()?.active_generation()
    }

    #[doc = r" Deletes a connection in one transaction: its archive rows, metadata ownership and source claims"]
    #[doc = r" go, and its journals drop on the next process. Deleting a deleted connection changes nothing."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns a missing-dependency error for a connection that was never created, or an adapter failure."]
    pub fn delete_connection(
        &mut self,
        connection_id: ConnectionId,
    ) -> Result<Revision, StorageError> {
        self.store.delete_connection(connection_id)
    }

    #[doc = r" Validates a connection deletion exactly as `delete_connection` would, without persisting it."]
    #[doc = r""]
    #[doc = r" Returns the revision the deletion would return now; a later deletion can differ if another"]
    #[doc = r" writer commits first."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns the errors `delete_connection` would return."]
    pub fn preview_connection_deletion(
        &mut self,
        connection_id: ConnectionId,
    ) -> Result<Revision, StorageError> {
        self.store.preview_connection_deletion(connection_id)
    }

    #[doc = r" Verifies physical invariants and returns per-collection logical digests."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns a typed corruption or backend error."]
    pub fn inspect_integrity(&self) -> Result<IntegrityReport, StorageError> {
        self.store.inspect_integrity()
    }
}
