#![doc = "`CoreLnConnectionError`: closed safe workflow failures of Core Lightning connections."]

use super::super::SyncAdmissionError;
use crate::cause::{CauseSource, Caused};
use crate::connections::{ConnectionStorageFailure, ReservedSourceOwner};
use clams_storage_sqlite::api::StorageError;
use std::fmt;
use thiserror::Error;

#[doc = r" Closed safe workflow failures. Source bytes and credentials never enter formatting."]
#[non_exhaustive]
#[derive(Error)]
pub enum CoreLnConnectionError {
    #[doc = r" The selected connection does not exist."]
    #[error("CoreLn connection does not exist")]
    MissingConnection,
    #[doc = r" The immutable adapter kind differs."]
    #[error("connection is not a CoreLn connection")]
    WrongConnectionKind,
    #[doc = r" Connection cleanup has started."]
    #[error("CoreLn connection is not active")]
    InactiveConnection,
    #[doc = r" No typed settings exist."]
    #[error("CoreLn connection is not configured")]
    MissingConfiguration,
    #[doc = r" Node, endpoint, network or operational bounds are invalid."]
    #[error("CoreLn configuration or source scope is invalid")]
    InvalidConfiguration,
    #[doc = r" The node's reported identity public key did not match the configured `--node-id`."]
    #[error(
        "CoreLn node identity mismatch: configured `--node-id` does not match the node's getinfo id; update the connection's --node-id to match the actual node"
    )]
    NodeIdentityMismatch,
    #[doc = r" The node's reported Bitcoin network did not match the configured `--network`."]
    #[error(
        "CoreLn node network mismatch: configured --network ({expected}) does not match the node's getinfo network ({actual})"
    )]
    NodeNetworkMismatch {
        #[doc = r" Configured network label."]
        expected: &'static str,
        #[doc = r" Network reported by the node."]
        actual: &'static str,
    },
    #[doc = r" Native node history is missing its reservation or belongs to another connection."]
    #[error("{}", .0.conflict_message("CoreLn", "node history", "node"))]
    SourceScopeOwnershipConflict(ReservedSourceOwner),
    #[doc = r" No native Bitcoin asset is registered for the configured network."]
    #[error(transparent)]
    UnregisteredAsset(#[from] crate::connections::UnregisteredBitcoinAsset),
    #[doc = r" Runtime rune authority is not supported."]
    #[error("CoreLn rune does not have the supported read-only authority")]
    InvalidRune,
    #[doc = r" Runtime CA input or HTTP client setup failed."]
    #[error("CoreLn transport or client configuration is invalid")]
    InvalidTransportConfiguration,
    #[doc = r" No current sync run is selected."]
    #[error("CoreLn sync has not started")]
    SyncNotStarted,
    #[doc = r" A connection, configuration, cursor, trust or run binding changed."]
    #[error("CoreLn configuration, trust or run changed; reopen the session")]
    StaleSession,
    #[doc = r" A retained successful response cannot be accepted as native source evidence."]
    #[error("CoreLn retained response cannot be accepted; its evidence is preserved")]
    InvalidResponse,
    #[doc = r" A response exceeded the response byte limit."]
    #[error("CoreLn {request} response exceeded the response byte limit")]
    ResponseTooLarge {
        #[doc = r" Provider request that produced the response."]
        request: &'static str,
    },
    #[doc = r" A response was not a valid answer to its request."]
    #[error("CoreLn {request} response is not a valid answer")]
    UnreadableResponse {
        #[doc = r" Provider request that produced the response."]
        request: &'static str,
    },
    #[doc = r" An atomic storage operation failed."]
    #[error("{}", .0.message("CoreLn storage operation failed; reopen the session to inspect or resume its retained run"))]
    Storage(ConnectionStorageFailure),
    #[doc = r" A caller-owned sync execution rejected this source or requested effect."]
    #[error("CoreLn sync admission stopped before the requested effect")]
    SyncAdmission(#[from] SyncAdmissionError),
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

impl From<StorageError> for CoreLnConnectionError {
    fn from(error: StorageError) -> Self {
        Self::Storage(error.into())
    }
}

impl fmt::Debug for CoreLnConnectionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, formatter)
    }
}

impl Caused for CoreLnConnectionError {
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
