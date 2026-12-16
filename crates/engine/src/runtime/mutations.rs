#![doc = "Engine connection mutations: creating and changing connections with revision results."]

use clams_storage_sqlite::api::{ConnectionKind, ConnectionState};

use crate::connections::Revocation;
use crate::plugins::InstalledPlugins;

use super::{
    ConnectionId, Engine, IntegrityReport, PreparedConnection, PublishedGeneration, Revision,
    StorageError,
};

#[doc = "What revoking a plugin connection's saved credential during deletion did."]
#[non_exhaustive]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DeletionRevocation {
    #[doc = "No active authorized plugin credential applied, or no plugin store was supplied."]
    NotApplicable,
    #[doc = "The server revoked the saved browser credential before local deletion."]
    Revoked,
    #[doc = "The credential came from a user-supplied file; revoke the API key at the provider."]
    ProviderManaged,
    #[doc = "Revocation failed with this reason; local deletion still proceeded."]
    Failed(String),
}

#[doc = "Outcome of deleting a connection."]
#[non_exhaustive]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConnectionDeletion {
    #[doc = "Root revision after deletion (unchanged when already deleted)."]
    pub revision: Revision,
    #[doc = "What happened when revoking a plugin connection's saved credential before deletion."]
    pub revocation: DeletionRevocation,
}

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
    #[doc = r" When `plugins` is provided and the connection is an active plugin connection with a saved"]
    #[doc = r" browser credential, the engine attempts to revoke that credential at the server before"]
    #[doc = r" deleting locally. A revocation failure does not prevent local deletion and is reported in"]
    #[doc = r" [`ConnectionDeletion::revocation`]."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns a missing-dependency error for a connection that was never created, or an adapter failure."]
    pub fn delete_connection(
        &mut self,
        connection_id: ConnectionId,
        plugins: Option<&mut InstalledPlugins>,
    ) -> Result<ConnectionDeletion, StorageError> {
        let active_plugin = self
            .read()?
            .connection_descriptor(connection_id)?
            .is_some_and(|desc| {
                desc.connection.state != ConnectionState::Deleted
                    && desc.connection.kind == ConnectionKind::Plugin
            });
        let revocation = match (active_plugin, plugins) {
            (true, Some(plugins)) => self.attempt_plugin_revocation(connection_id, plugins),
            _ => DeletionRevocation::NotApplicable,
        };
        let revision = self.store.delete_connection(connection_id)?;
        Ok(ConnectionDeletion {
            revision,
            revocation,
        })
    }

    fn attempt_plugin_revocation(
        &self,
        connection_id: ConnectionId,
        plugins: &mut InstalledPlugins,
    ) -> DeletionRevocation {
        match self.revoke_plugin_credential(connection_id, plugins) {
            Ok(Revocation::Revoked) => DeletionRevocation::Revoked,
            Ok(Revocation::ProviderManaged) => DeletionRevocation::ProviderManaged,
            Ok(Revocation::NotAuthorized) => DeletionRevocation::NotApplicable,
            Err(error) => DeletionRevocation::Failed(error.to_string()),
        }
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
