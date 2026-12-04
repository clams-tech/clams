#![doc = r" Failure vocabulary, validated settings state and configuration shared by the Lightning node connections."]

pub(crate) mod archive_plan;
pub(crate) mod configure;
pub(crate) mod offline_import;
pub(crate) mod options;
pub(crate) mod state;

use super::SyncAdmissionError;
use clams_source::Timestamp;
use clams_storage_sqlite::api::StorageError;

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
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum CommonNodeFailure {
    MissingConnection,
    WrongConnectionKind,
    InactiveConnection,
    MissingConfiguration,
    SourceScopeOwnershipConflict,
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

    fn source_scope_ownership_conflict() -> Self {
        CommonNodeFailure::SourceScopeOwnershipConflict.into()
    }

    fn stale_session() -> Self {
        CommonNodeFailure::StaleSession.into()
    }

    fn admission(&self) -> Option<&SyncAdmissionError>;
}
