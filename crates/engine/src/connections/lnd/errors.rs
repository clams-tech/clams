#![doc = "`LndConnectionError`: closed safe workflow failures of LND connections."]

use super::super::SyncAdmissionError;
use crate::cause::{CauseSource, Caused};
use crate::connections::{ConnectionStorageFailure, ReservedSourceOwner};
use clams_storage_sqlite::api::StorageError;
use std::fmt;
use thiserror::Error;

#[doc = r" Closed safe workflow failures. Source bytes and credentials never enter formatting."]
#[non_exhaustive]
#[derive(Error)]
pub enum LndConnectionError {
    #[doc = r" The selected connection is not an active, configured Lnd connection."]
    #[error("{}", .0.message())]
    Selection(LndSelectionError),
    #[doc = r" Node, endpoint, network or operational bounds are invalid."]
    #[error("Lnd configuration or source scope is invalid")]
    InvalidConfiguration,
    #[doc = r" The node's reported identity public key did not match the configured `--node-id`."]
    #[error(
        "Lnd node identity mismatch: configured `--node-id` does not match the node's GetInfo identity_pubkey; update the connection's --node-id to match the actual node"
    )]
    NodeIdentityMismatch,
    #[doc = r" The node's reported Bitcoin network did not match the configured `--network`."]
    #[error(
        "Lnd node network mismatch: configured --network ({expected}) does not match the node's GetInfo network ({actual})"
    )]
    NodeNetworkMismatch {
        #[doc = r" Configured network label."]
        expected: &'static str,
        #[doc = r" Network reported by the node."]
        actual: &'static str,
    },
    #[doc = r" A reconfiguration changes the transport source identity of streams which"]
    #[doc = r" already retain accepted evidence."]
    #[error("Lnd transport cannot change after evidence is retained for this connection")]
    TransportChangeAfterEvidence,
    #[doc = r" The native node namespace is absent or reserved to another connection."]
    #[error("{}", .0.conflict_message("Lnd", "node history", "node"))]
    SourceScopeOwnershipConflict(ReservedSourceOwner),
    #[doc = r" No native Bitcoin asset is registered for the configured network."]
    #[error(transparent)]
    UnregisteredAsset(#[from] crate::connections::UnregisteredBitcoinAsset),
    #[doc = r" Runtime macaroon authority is not supported."]
    #[error("Lnd macaroon does not have the supported read-only authority")]
    InvalidMacaroon,
    #[doc = r" Runtime CA input or HTTP client setup failed."]
    #[error("Lnd TLS or client configuration is invalid")]
    InvalidTransportConfiguration,
    #[doc = r" The caller sync time cannot form a positive native forwarding bound."]
    #[error("Lnd sync time must be a positive supported Unix second")]
    InvalidSyncTime,
    #[doc = r" No current sync run is selected."]
    #[error("Lnd sync has not started")]
    SyncNotStarted,
    #[doc = r" The gRPC session would run inside an async context where the"]
    #[doc = r" synchronous step cannot drive its current-thread runtime."]
    #[error("Lnd gRPC synchronous session cannot run inside a Tokio runtime")]
    NestedRuntime,
    #[doc = r" A connection, configuration, cursor, trust or run binding changed."]
    #[error("Lnd configuration, trust or run changed; reopen the session")]
    StaleSession,
    #[doc = r" A retained successful response cannot be accepted as native source evidence."]
    #[error("Lnd retained response cannot be accepted; its evidence is preserved")]
    InvalidResponse,
    #[doc = r" A response exceeded the response byte limit."]
    #[error("Lnd {request} response exceeded the response byte limit")]
    ResponseTooLarge {
        #[doc = r" Provider request that produced the response."]
        request: &'static str,
    },
    #[doc = r" A response was not a valid answer to its request."]
    #[error("Lnd {request} response is not a valid answer")]
    UnreadableResponse {
        #[doc = r" Provider request that produced the response."]
        request: &'static str,
    },
    #[doc = r" LNC authenticated peer or handshake authority did not match this run."]
    #[error("LNC authenticated transport authority did not match the retained run")]
    LncTransportAuthority,
    #[doc = r" A caller-owned sync execution rejected this source or requested effect."]
    #[error("Lnd sync admission stopped before the requested effect")]
    SyncAdmission(#[from] SyncAdmissionError),
    #[doc = r" An atomic storage operation failed."]
    #[error("{}", .0.message("Lnd storage operation failed; reopen the session to inspect or resume its retained run"))]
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

#[doc = r" Why the selected connection cannot serve as an active, configured Lnd connection."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LndSelectionError {
    #[doc = r" The selected connection does not exist."]
    MissingConnection,
    #[doc = r" The immutable adapter kind differs."]
    WrongConnectionKind,
    #[doc = r" Connection cleanup has started."]
    InactiveConnection,
    #[doc = r" No typed settings exist."]
    MissingConfiguration,
}

impl LndSelectionError {
    const fn message(self) -> &'static str {
        match self {
            Self::MissingConnection => "Lnd connection does not exist",
            Self::WrongConnectionKind => "connection is not a Lnd connection",
            Self::InactiveConnection => "Lnd connection is not active",
            Self::MissingConfiguration => "Lnd connection is not configured",
        }
    }
}

impl From<LndSelectionError> for LndConnectionError {
    fn from(error: LndSelectionError) -> Self {
        Self::Selection(error)
    }
}

impl From<StorageError> for LndConnectionError {
    fn from(error: StorageError) -> Self {
        Self::Storage(error.into())
    }
}

impl fmt::Debug for LndConnectionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, formatter)
    }
}

impl Caused for LndConnectionError {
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
