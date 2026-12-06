#![doc = "`NwcConnectionError`: closed safe failures for the live NWC workflow."]

use super::super::SyncAdmissionError;
use super::super::node_connection::{CommonNodeFailure, NodeFailure, ReservedSourceOwner};
use crate::cause::{CauseSource, Caused};
use crate::connections::ConnectionStorageFailure;
use clams_nwc::NwcError;
use clams_storage_sqlite::api::StorageError;
use std::fmt;

#[doc = r" Closed safe failures for the live NWC workflow."]
#[non_exhaustive]
#[derive(thiserror::Error)]
pub enum NwcConnectionError {
    #[doc = r" The selected connection does not exist."]
    #[error("NWC connection does not exist")]
    MissingConnection,
    #[doc = r" The immutable adapter kind differs."]
    #[error("connection is not an NWC connection")]
    WrongConnectionKind,
    #[doc = r" Connection cleanup has started."]
    #[error("NWC connection is not active")]
    InactiveConnection,
    #[doc = r" No typed NWC settings exist."]
    #[error("NWC connection is not configured")]
    MissingConfiguration,
    #[doc = r" Credential-free settings or source scope are invalid."]
    #[error("NWC configuration or source scope is invalid")]
    InvalidConfiguration,
    #[doc = r" The NWC namespace is absent or reserved to another connection."]
    #[error("{}", .0.conflict_message("NWC", "source history", "source"))]
    SourceScopeOwnershipConflict(ReservedSourceOwner),
    #[doc = r" No native Bitcoin asset is registered for the configured network."]
    #[error(transparent)]
    UnregisteredAsset(#[from] crate::connections::UnregisteredBitcoinAsset),
    #[doc = r" The pairing string was rejected; the message names the broken part without its text."]
    #[error(transparent)]
    Pairing(NwcError),
    #[doc = r" Runtime client secret is invalid or derives another client key."]
    #[error("NWC runtime credential does not match the connection")]
    InvalidCredential,
    #[doc = r" Runtime client secret was rejected as a credential."]
    #[error("NWC runtime credential does not match the connection")]
    Credential(#[source] NwcError),
    #[doc = r" Runtime TLS trust or relay selection input was rejected by the relay transport."]
    #[error("NWC TLS trust configuration is invalid")]
    InvalidTransportConfiguration,
    #[doc = r" The private Tokio runtime failed to build."]
    #[error("NWC private runtime could not be created")]
    Runtime(#[source] std::io::Error),
    #[doc = r" A synchronous method was called from an entered Tokio runtime."]
    #[error("NWC synchronous session cannot run inside a Tokio runtime")]
    NestedRuntime,
    #[doc = r" The caller time does not convert to a positive Unix second."]
    #[error("NWC sync time must be a positive supported Unix second")]
    InvalidSyncTime,
    #[doc = r" Connection, configuration or namespace changed since the session opened."]
    #[error("NWC configuration or authority changed")]
    StaleSession,
    #[doc = r" Relay bootstrap failed for a safe closed reason."]
    #[error("NWC relay bootstrap failed")]
    RelayConnect(clams_nwc::relay::RelayConnectFailureKind),
    #[doc = r" A list request failed on the relay; nothing was stored."]
    #[error("NWC list request failed")]
    RelayCall(clams_source::nwc::RelayCallFailureKind),
    #[doc = r" The wallet service answered with an error or a page that cannot be accepted; nothing was stored."]
    #[error("NWC list response cannot be accepted")]
    InvalidResponse,
    #[doc = r" The shared invocation stopped or rejected this connection's admission."]
    #[error("NWC sync stopped before the next admitted operation")]
    SyncAdmission(SyncAdmissionError),
    #[doc = r" An atomic storage operation failed. Retry the same live session first."]
    #[error("{}", .0.message("NWC storage operation failed; retry this same session before reopening"))]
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

impl Caused for NwcConnectionError {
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

impl NodeFailure for NwcConnectionError {
    fn admission(&self) -> Option<&SyncAdmissionError> {
        if let Self::SyncAdmission(admission) = self {
            Some(admission)
        } else {
            None
        }
    }
}

impl From<CommonNodeFailure> for NwcConnectionError {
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

impl From<ConnectionStorageFailure> for NwcConnectionError {
    fn from(failure: ConnectionStorageFailure) -> Self {
        Self::Storage(failure)
    }
}

impl From<StorageError> for NwcConnectionError {
    fn from(error: StorageError) -> Self {
        Self::Storage(error.into())
    }
}

impl From<SyncAdmissionError> for NwcConnectionError {
    fn from(error: SyncAdmissionError) -> Self {
        Self::SyncAdmission(error)
    }
}

impl fmt::Debug for NwcConnectionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, formatter)
    }
}
