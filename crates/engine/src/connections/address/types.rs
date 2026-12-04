#![doc = "Address connection request types."]

use crate::connections::failure_class::{Lifecycle, connection_storage_class};
use crate::connections::sync::failure::{ClassifySyncFailure, SyncFailureClass};
use crate::connections::{
    ConfigurationRejection, ConnectionStorageFailure, SourceIdentityConflict,
};
use clams_ledger::ConnectionId;
use clams_storage_sqlite::api::StorageError;
use clams_storage_sqlite::api::catalogue::AddressConnectionConfiguration;
use std::fmt;

#[doc = r" An exact configuration replacement for one registered Address connection."]
#[non_exhaustive]
#[derive(Clone)]
pub struct ConfigureAddressConnectionRequest {
    #[doc = r" Existing connection to configure."]
    pub connection_id: ConnectionId,
    #[doc = r" Complete provider and finite address scope."]
    pub configuration: AddressConnectionConfiguration,
}

impl ConfigureAddressConnectionRequest {
    #[doc = r" Builds a configuration replacement request for an Address connection."]
    #[must_use]
    pub const fn new(
        connection_id: ConnectionId,
        configuration: AddressConnectionConfiguration,
    ) -> Self {
        Self {
            connection_id,
            configuration,
        }
    }
}

#[doc = r" Safe Address workflow failures never include endpoint or address text."]
#[non_exhaustive]
#[derive(thiserror::Error)]
pub enum AddressConnectionError {
    #[doc = r" The connection identity does not exist."]
    #[error("address connection does not exist")]
    MissingConnection,
    #[doc = r" The connection has another immutable adapter kind."]
    #[error("connection is not an Address connection")]
    WrongConnectionKind,
    #[doc = r" The connection is being deleted."]
    #[error("address connection is not active")]
    InactiveConnection,
    #[doc = r" Display or typed provider configuration is absent."]
    #[error("address connection is not configured")]
    MissingConfiguration,
    #[doc = r" Address, network, endpoint, source identity, or bounds are invalid."]
    #[error("address connection configuration is invalid")]
    InvalidConfiguration,
    #[doc = r" A setting or retained run was rejected; the source names the closed reason."]
    #[error("address connection configuration is invalid")]
    RejectedConfiguration(#[from] ConfigurationRejection),
    #[doc = r" Another connection already owns these addresses."]
    #[error(transparent)]
    DuplicateSource(#[from] SourceIdentityConflict),
    #[doc = r" No native Bitcoin asset is registered for the configured network."]
    #[error(transparent)]
    UnregisteredAsset(#[from] crate::connections::UnregisteredBitcoinAsset),
    #[doc = r" Durable storage failed."]
    #[error("{}", .0.message("address connection storage operation failed"))]
    Storage(ConnectionStorageFailure),
}

impl From<ConnectionStorageFailure> for AddressConnectionError {
    fn from(failure: ConnectionStorageFailure) -> Self {
        Self::Storage(failure)
    }
}

impl From<StorageError> for AddressConnectionError {
    fn from(error: StorageError) -> Self {
        Self::Storage(error.into())
    }
}

impl AddressConnectionError {
    pub(super) fn rejected(cause: impl std::error::Error + Send + Sync + 'static) -> Self {
        Self::RejectedConfiguration(ConfigurationRejection::unclassified(cause))
    }
}

impl fmt::Debug for AddressConnectionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, formatter)
    }
}

impl ClassifySyncFailure for AddressConnectionError {
    fn failure_class(&self) -> SyncFailureClass {
        match self {
            Self::Storage(failure) => connection_storage_class(failure),
            Self::MissingConnection => Lifecycle::Missing.class(),
            Self::WrongConnectionKind => Lifecycle::WrongKind.class(),
            Self::InactiveConnection => Lifecycle::Inactive.class(),
            Self::MissingConfiguration => Lifecycle::NotConfigured.class(),
            Self::InvalidConfiguration
            | Self::RejectedConfiguration(_)
            | Self::DuplicateSource(_)
            | Self::UnregisteredAsset(_) => Lifecycle::Invalid.class(),
        }
    }
}
