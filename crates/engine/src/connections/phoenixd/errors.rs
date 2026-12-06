#![doc = "`PhoenixdConnectionError`: closed lifecycle failures with no endpoint, credential or response content."]

use super::super::SyncAdmissionError;
use crate::cause::{CauseSource, Caused};
use crate::connections::ConnectionStorageFailure;
use crate::connections::node_connection::{CommonNodeFailure, NodeFailure, ReservedSourceOwner};
use clams_storage_sqlite::api::StorageError;
use std::fmt;
use thiserror::Error;

#[doc = r" Closed Phoenixd lifecycle failures with no endpoint, credential, or response content."]
#[non_exhaustive]
#[derive(Error)]
pub enum PhoenixdConnectionError {
    #[doc = r" The selected connection does not exist."]
    #[error("Phoenixd connection does not exist")]
    MissingConnection,
    #[doc = r" The immutable adapter kind differs."]
    #[error("connection is not a Phoenixd connection")]
    WrongConnectionKind,
    #[doc = r" Connection cleanup has started."]
    #[error("Phoenixd connection is not active")]
    InactiveConnection,
    #[doc = r" No typed Phoenixd settings exist."]
    #[error("Phoenixd connection is not configured")]
    MissingConfiguration,
    #[doc = r" Node, endpoint, network, or operational bounds are invalid."]
    #[error("Phoenixd configuration or source scope is invalid")]
    InvalidConfiguration,
    #[doc = r" Native node history is reserved to another connection."]
    #[error("{}", .0.conflict_message("Phoenixd", "node history", "node"))]
    SourceScopeOwnershipConflict(ReservedSourceOwner),
    #[doc = r" No native Bitcoin asset is registered for the configured network."]
    #[error(transparent)]
    UnregisteredAsset(#[from] crate::connections::UnregisteredBitcoinAsset),
    #[doc = r" The connection already imports CSV statements, so native sync is rejected."]
    #[error(
        "Phoenixd connection already uses CSV statement import; native sync cannot be configured"
    )]
    ConnectionUsesCsvImport,
    #[doc = r" The runtime limited-access password is invalid."]
    #[error("invalid asserted limited-access Phoenixd credential")]
    InvalidCredential,
    #[doc = r" Runtime CA input or HTTP client setup failed."]
    #[error("invalid Phoenixd TLS or client configuration")]
    InvalidTransportConfiguration,
    #[doc = r" A connection or configuration binding changed."]
    #[error("Phoenixd connection or configuration changed")]
    StaleSession,
    #[doc = r" A successful response cannot be accepted; nothing was stored."]
    #[error("Phoenixd response cannot be accepted")]
    InvalidResponse,
    #[doc = r" The daemon failed or answered with a non-success status; nothing was stored."]
    #[error("Phoenixd request failed")]
    ProviderFailure,
    #[doc = r" A caller-owned sync execution rejected this source or requested effect."]
    #[error("Phoenixd sync admission stopped before the requested effect")]
    SyncAdmission(#[from] SyncAdmissionError),
    #[doc = r" An atomic storage operation failed."]
    #[error("{}", .0.message("Phoenixd storage operation failed; retry the same operation with the same inputs, using the same sync session if one is active"))]
    Storage(ConnectionStorageFailure),
    #[doc = r" The wrapped failure, with the underlying cause kept for the error source chain."]
    #[error("{error}")]
    Caused {
        #[doc = r" The classified failure."]
        error: Box<Self>,
        #[doc = r" The lower-level failure which produced it."]
        #[source]
        source: CauseSource,
    },
}

impl From<StorageError> for PhoenixdConnectionError {
    fn from(error: StorageError) -> Self {
        Self::Storage(error.into())
    }
}

impl fmt::Debug for PhoenixdConnectionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, formatter)
    }
}



impl Caused for PhoenixdConnectionError {
    fn caused(error: Box<Self>, source: CauseSource) -> Self {
        Self::Caused { error, source }
    }

    fn wrapped(&self) -> Option<&Self> {
        if let Self::Caused { error, .. } = self {
            Some(error)
        } else {
            None
        }
    }
}

impl From<CommonNodeFailure> for PhoenixdConnectionError {
    fn from(failure: CommonNodeFailure) -> Self {
        match failure {
            CommonNodeFailure::MissingConnection => Self::MissingConnection,
            CommonNodeFailure::WrongConnectionKind => Self::WrongConnectionKind,
            CommonNodeFailure::InactiveConnection => Self::InactiveConnection,
            CommonNodeFailure::MissingConfiguration => Self::MissingConfiguration,
            CommonNodeFailure::SourceScopeOwnershipConflict(owner) => {
                Self::SourceScopeOwnershipConflict(owner)
            }
            CommonNodeFailure::StaleSession => Self::StaleSession,
        }
    }
}

impl NodeFailure for PhoenixdConnectionError {
    fn admission(&self) -> Option<&SyncAdmissionError> {
        if let Self::SyncAdmission(admission) = self {
            Some(admission)
        } else {
            None
        }
    }
}
