#![doc = "The lifecycle failure classes shared by every connection family."]

use crate::connections::sync::failure::SyncFailureClass;
use crate::connections::{ConnectionStorageFailure, ConnectionSyncError};
use clams_storage_sqlite::api::StorageError;

#[doc = r" The lifecycle failures every connection family reports, shared so each family maps"]
#[doc = r" its variants to one class definition."]
#[derive(Clone, Copy)]
pub(in crate::connections) enum Lifecycle {
    Missing,
    WrongKind,
    Inactive,
    NotConfigured,
    Invalid,
}

impl Lifecycle {
    pub(in crate::connections) fn class(self) -> SyncFailureClass {
        match self {
            Self::Missing | Self::WrongKind => SyncFailureClass::Gone,
            Self::Inactive => SyncFailureClass::Stale,
            Self::NotConfigured | Self::Invalid => SyncFailureClass::Configuration,
        }
    }
}

#[doc = r" The class of a storage failure: a named bound keeps its limit, so it is never"]
#[doc = r" presented as a retryable failure."]
pub(in crate::connections) const fn storage_class(error: &StorageError) -> SyncFailureClass {
    if let StorageError::LimitExceeded {
        resource, maximum, ..
    } = error
    {
        SyncFailureClass::Limit {
            resource,
            maximum: *maximum,
        }
    } else {
        SyncFailureClass::Storage
    }
}

#[doc = r" The class of a connection family's wrapped storage failure."]
pub(in crate::connections) const fn connection_storage_class(
    failure: &ConnectionStorageFailure,
) -> SyncFailureClass {
    match failure {
        ConnectionStorageFailure::Failed(error) => storage_class(error),
    }
}

#[doc = r" The generic sync code of a connection family's wrapped storage failure."]
pub(in crate::connections) const fn connection_storage_error(
    failure: &ConnectionStorageFailure,
) -> ConnectionSyncError {
    if let SyncFailureClass::Limit { resource, maximum } = connection_storage_class(failure) {
        ConnectionSyncError::ResourceLimit { resource, maximum }
    } else {
        ConnectionSyncError::Storage
    }
}
