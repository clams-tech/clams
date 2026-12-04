#![doc = "`WalletConnectionError`: safe wallet failures that never expose descriptors, keys or endpoints."]

use crate::connections::failure_class::{Lifecycle, connection_storage_class};
use crate::connections::sync::failure::{ClassifySyncFailure, SyncFailureClass};
use crate::connections::{
    ConfigurationRejection, ConnectionStorageFailure, SourceIdentityConflict,
};
use clams_storage_sqlite::api::StorageError;
use std::fmt;

#[doc = r" Safe wallet failures never expose descriptors, keys, endpoints, or bodies."]
#[non_exhaustive]
#[derive(thiserror::Error)]
pub enum WalletConnectionError {
    #[doc = r" The connection identity does not exist."]
    #[error("wallet connection does not exist")]
    MissingConnection,
    #[doc = r" The connection has another immutable adapter kind."]
    #[error("connection is not the requested wallet kind")]
    WrongConnectionKind,
    #[doc = r" The connection is being deleted."]
    #[error("wallet connection is not active")]
    InactiveConnection,
    #[doc = r" Typed wallet settings are absent."]
    #[error("wallet connection is not configured")]
    MissingConfiguration,
    #[doc = r" Public definition, provider, policy, or bounds are invalid."]
    #[error("wallet connection configuration is invalid")]
    InvalidConfiguration,
    #[doc = r" A definition, provider, or policy was rejected; the source names the closed reason."]
    #[error("wallet connection configuration is invalid")]
    RejectedConfiguration(#[from] ConfigurationRejection),
    #[doc = r" Another connection already owns these wallet definitions."]
    #[error(transparent)]
    DuplicateSource(#[from] SourceIdentityConflict),
    #[doc = r" No native Bitcoin asset is registered for the configured network."]
    #[error(transparent)]
    UnregisteredAsset(#[from] crate::connections::UnregisteredBitcoinAsset),
    #[doc = r" A count or index did not fit its bounded integer type."]
    #[error("wallet count exceeds its supported range")]
    Counter(#[source] std::num::TryFromIntError),
    #[doc = r" Durable storage failed; details remain redacted."]
    #[error("{}", .0.message("wallet connection storage operation failed"))]
    Storage(ConnectionStorageFailure),
}

impl WalletConnectionError {
    #[doc = r" Rejects a definition, provider, or policy, keeping the parser or validator failure."]
    pub(super) fn rejected(cause: impl std::error::Error + Send + Sync + 'static) -> Self {
        Self::RejectedConfiguration(ConfigurationRejection::unclassified(cause))
    }
}

impl From<std::num::TryFromIntError> for WalletConnectionError {
    fn from(error: std::num::TryFromIntError) -> Self {
        Self::Counter(error)
    }
}

impl From<ConnectionStorageFailure> for WalletConnectionError {
    fn from(failure: ConnectionStorageFailure) -> Self {
        Self::Storage(failure)
    }
}

impl From<StorageError> for WalletConnectionError {
    fn from(error: StorageError) -> Self {
        Self::Storage(error.into())
    }
}

impl fmt::Debug for WalletConnectionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl ClassifySyncFailure for WalletConnectionError {
    fn failure_class(&self) -> SyncFailureClass {
        match self {
            Self::MissingConnection => Lifecycle::Missing.class(),
            Self::WrongConnectionKind => Lifecycle::WrongKind.class(),
            Self::InactiveConnection => Lifecycle::Inactive.class(),
            Self::MissingConfiguration => Lifecycle::NotConfigured.class(),
            Self::InvalidConfiguration
            | Self::RejectedConfiguration(_)
            | Self::DuplicateSource(_)
            | Self::UnregisteredAsset(_) => Lifecycle::Invalid.class(),
            Self::Storage(failure) => connection_storage_class(failure),
            Self::Counter(_) => SyncFailureClass::Provider,
        }
    }
}
