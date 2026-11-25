#![doc = "Maps connection-family failures onto the closed generic sync codes."]

use super::model::ConnectionSyncError;
use crate::connections::SyncStop;

#[doc = r" How a connection-family failure maps onto the closed generic sync codes."]
#[derive(Clone, Copy)]
pub(in crate::connections) enum SyncFailureClass {
    Stale,
    Gone,
    Storage,
    Configuration,
    Provider,
    Limit {
        resource: &'static str,
        maximum: u64,
    },
}

#[doc = r" A connection-family error that classifies into a generic sync code."]
pub(in crate::connections) trait ClassifySyncFailure {
    fn failure_class(&self) -> SyncFailureClass;
}

pub(in crate::connections::sync) fn map_error<
    E: ClassifySyncFailure + std::error::Error + 'static,
>(
    error: &E,
) -> (Option<ConnectionSyncError>, Option<SyncStop>) {
    let mapped = match error.failure_class() {
        SyncFailureClass::Stale => (Some(ConnectionSyncError::StaleSource), None),
        SyncFailureClass::Storage => (Some(ConnectionSyncError::Storage), None),
        SyncFailureClass::Gone | SyncFailureClass::Configuration => {
            (Some(ConnectionSyncError::InvalidConfiguration), None)
        }
        SyncFailureClass::Provider => (Some(ConnectionSyncError::ProviderFailure(None)), None),
        SyncFailureClass::Limit { resource, maximum } => (
            Some(ConnectionSyncError::ResourceLimit { resource, maximum }),
            None,
        ),
    };
    if let (Some(code), _) = mapped {
        crate::logging::sync_failure(code.code(), error);
    }
    mapped
}

pub(in crate::connections::sync) fn map_preflight_error<
    E: ClassifySyncFailure + std::error::Error + 'static,
>(
    error: &E,
) -> ConnectionSyncError {
    map_error(error)
        .0
        .unwrap_or(ConnectionSyncError::InvalidConfiguration)
}

impl ClassifySyncFailure for clams_ledger::IdError {
    fn failure_class(&self) -> SyncFailureClass {
        SyncFailureClass::Configuration
    }
}
