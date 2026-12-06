#![doc = "Liquid descriptor connection request types."]

use crate::connections::failure_class::{Lifecycle, connection_storage_class};
use crate::connections::sync::failure::{ClassifySyncFailure, SyncFailureClass};
use crate::connections::{ConfigurationRejection, ConnectionStorageFailure};
use clams_ledger::ConnectionId;
use clams_ledger::{Generation, Revision};
use clams_source::Timestamp;
use clams_storage_sqlite::api::StorageError;
use clams_storage_sqlite::api::catalogue::LiquidDescriptorConnectionConfiguration;
use serde::Serialize;

#[non_exhaustive]
#[derive(Clone)]
#[doc = r" Complete settings replacement for one registered Liquid descriptor connection."]
pub struct ConfigureLiquidDescriptorConnectionRequest {
    #[doc = r" Existing Liquid descriptor connection."]
    pub connection_id: ConnectionId,
    #[doc = r" Watch-only confidential descriptor members and provider settings; viewing material is stored separately."]
    pub configuration: LiquidDescriptorConnectionConfiguration,
}

impl ConfigureLiquidDescriptorConnectionRequest {
    #[doc = r" Builds a settings replacement request for a Liquid descriptor connection."]
    #[must_use]
    pub const fn new(
        connection_id: ConnectionId,
        configuration: LiquidDescriptorConnectionConfiguration,
    ) -> Self {
        Self {
            connection_id,
            configuration,
        }
    }
}

#[non_exhaustive]
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[doc = r" Safe connection sync metadata with all descriptors and endpoints omitted."]
pub struct LiquidDescriptorSyncStatus {
    #[doc = r" Current connection lifecycle generation."]
    pub connection_generation: Generation,
    #[doc = r" Current catalogue configuration revision."]
    pub configuration_revision: Revision,
    #[doc = r" The archive `data_revision`; it advances only when archived facts change."]
    pub data_revision: u64,
    #[doc = r" Time the archive last reached a complete scan."]
    pub last_sync: Option<Timestamp>,
    #[doc = r" The current archive revision as a run name, absent before the first sync."]
    pub run_id: Option<String>,
    #[doc = r" Whether the archive scan reached its natural end."]
    pub complete: bool,
}

#[doc = r" Sanitized Liquid descriptor connection workflow failure."]
#[non_exhaustive]
#[derive(thiserror::Error)]
pub enum LiquidDescriptorConnectionError {
    #[doc = r" The connection identity does not exist."]
    #[error("Liquid descriptor connection does not exist")]
    MissingConnection,
    #[doc = r" The identity belongs to another immutable adapter kind."]
    #[error("connection is not a Liquid descriptor connection")]
    WrongConnectionKind,
    #[doc = r" The connection is not active."]
    #[error("Liquid descriptor connection is not active")]
    InactiveConnection,
    #[doc = r" Public settings have not been configured."]
    #[error("Liquid descriptor connection is not configured")]
    MissingConfiguration,
    #[doc = r" Stored settings or raw configuration are invalid."]
    #[error("Liquid descriptor connection configuration is invalid")]
    InvalidConfiguration,
    #[doc = r" A setting or retained run was rejected; the source names the closed reason."]
    #[error("Liquid descriptor connection configuration is invalid")]
    RejectedConfiguration(#[from] ConfigurationRejection),
    #[doc = r" A Liquid descriptor failed sanitized validation."]
    #[error("Liquid descriptor connection configuration is invalid: {0}")]
    Descriptor(#[from] clams_liquid_wallet::DescriptorError),
    #[doc = r" Durable storage failed."]
    #[error("{}", .0.message("Liquid descriptor connection storage operation failed"))]
    Storage(ConnectionStorageFailure),
}

impl From<StorageError> for LiquidDescriptorConnectionError {
    fn from(error: StorageError) -> Self {
        Self::Storage(error.into())
    }
}

impl LiquidDescriptorConnectionError {
    pub(super) fn rejected(cause: impl std::error::Error + Send + Sync + 'static) -> Self {
        Self::RejectedConfiguration(ConfigurationRejection::unclassified(cause))
    }
}

impl std::fmt::Debug for LiquidDescriptorConnectionError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(self, formatter)
    }
}

impl ClassifySyncFailure for LiquidDescriptorConnectionError {
    fn failure_class(&self) -> SyncFailureClass {
        let lifecycle = match self {
            Self::Storage(failure) => return connection_storage_class(failure),
            Self::MissingConnection => Lifecycle::Missing,
            Self::WrongConnectionKind => Lifecycle::WrongKind,
            Self::InactiveConnection => Lifecycle::Inactive,
            Self::MissingConfiguration => Lifecycle::NotConfigured,
            Self::InvalidConfiguration | Self::RejectedConfiguration(_) | Self::Descriptor(_) => {
                Lifecycle::Invalid
            }
        };
        lifecycle.class()
    }
}
