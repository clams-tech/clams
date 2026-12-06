#![doc = r" Failure vocabulary, validated settings state and configuration shared by the Lightning node connections."]

pub(crate) mod archive_plan;
pub(crate) mod configure;
pub(crate) mod offline_import;
pub(crate) mod options;
pub(crate) mod state;

use super::SyncAdmissionError;
use crate::EngineRead;
use clams_ledger::ConnectionId;
use clams_source::Timestamp;
use clams_storage_sqlite::api::{QuotedText, StorageError};

#[doc = r" Another connection that already holds a native node or source history reservation, when known."]
#[non_exhaustive]
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ReservedSourceOwner {
    #[doc = r" Owning connection identifier, when another connection holds the reservation."]
    pub connection_id: Option<ConnectionId>,
    #[doc = r" Owning connection label, when its configuration is still retained."]
    pub label: Option<String>,
}

impl ReservedSourceOwner {
    #[doc = r" Builds an owner descriptor for a known owning connection."]
    #[must_use]
    pub const fn new(connection_id: ConnectionId, label: Option<String>) -> Self {
        Self {
            connection_id: Some(connection_id),
            label,
        }
    }

    #[doc = r" Looks up the owning connection's label when `owner` is present."]
    pub(crate) fn lookup(
        read: &EngineRead<'_>,
        owner: Option<ConnectionId>,
    ) -> Result<Self, StorageError> {
        let Some(connection_id) = owner else {
            return Ok(Self::default());
        };
        let label = read
            .connection_configuration(connection_id)?
            .map(|record| record.configuration.label);
        Ok(Self {
            connection_id: Some(connection_id),
            label,
        })
    }

    #[doc = r" Builds a clear conflict message naming the owning connection and both remedies."]
    #[must_use]
    pub(crate) fn conflict_message(&self, family: &str, subject: &str, entity: &str) -> String {
        let Some(connection_id) = self.connection_id else {
            return format!(
                "{family} {subject} is not reserved to this connection; reconfigure with `clams connection update` or delete and re-add the connection"
            );
        };
        let owner = match self.label.as_deref() {
            Some(label) => format!("\"{}\" ({connection_id})", QuotedText(label)),
            None => format!("connection {connection_id}"),
        };
        let selector = match self.label.as_deref() {
            Some(label) => format!("\"{}\"", QuotedText(label)),
            None => connection_id.to_string(),
        };
        format!(
            "{family} {subject} is already reserved to {owner}; one book can only track each {entity} once (not through a second transport). Update the existing connection with `clams connection update {selector}` or delete it first with `clams connection delete {selector}` before adding another transport"
        )
    }
}

#[doc = r" Explicit completion facts used only when the pending work is a local seal."]
#[non_exhaustive]
#[derive(Clone, Copy)]
pub struct NodeSyncCompletion {
    #[doc = r" Local time at which successful partial traversal was recognized."]
    pub completed_at: Timestamp,
}

impl NodeSyncCompletion {
    #[doc = r" Builds completion facts from the caller-observed local time."]
    #[must_use]
    pub const fn new(completed_at: Timestamp) -> Self {
        Self { completed_at }
    }
}

#[doc = r" Failures every Lightning node connection reports with the same meaning."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum CommonNodeFailure {
    MissingConnection,
    WrongConnectionKind,
    InactiveConnection,
    MissingConfiguration,
    SourceScopeOwnershipConflict(ReservedSourceOwner),
    StaleSession,
}

pub(crate) trait NodeFailure:
    From<StorageError>
    + From<CommonNodeFailure>
    + From<super::UnregisteredBitcoinAsset>
    + crate::cause::Caused
    + std::error::Error
    + Send
    + Sync
    + 'static
{
    fn missing_connection() -> Self {
        CommonNodeFailure::MissingConnection.into()
    }

    fn wrong_connection_kind() -> Self {
        CommonNodeFailure::WrongConnectionKind.into()
    }

    fn inactive_connection() -> Self {
        CommonNodeFailure::InactiveConnection.into()
    }

    fn missing_configuration() -> Self {
        CommonNodeFailure::MissingConfiguration.into()
    }

    fn source_scope_ownership_conflict(owner: ReservedSourceOwner) -> Self {
        CommonNodeFailure::SourceScopeOwnershipConflict(owner).into()
    }

    fn stale_session() -> Self {
        CommonNodeFailure::StaleSession.into()
    }

    fn admission(&self) -> Option<&SyncAdmissionError>;
}
