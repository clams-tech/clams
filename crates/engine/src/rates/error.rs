#![doc = "`RatesError`: failures of rate sync and lookup."]

use clams_rates::{EndpointError, ModelError};
use clams_storage_sqlite::api::StorageError;

#[doc = r" Failures of rate sync and lookup. Network failures are reported in the sync receipt, not here."]
#[derive(Debug, thiserror::Error)]
pub enum RatesError {
    #[doc = r" Local rate storage failed."]
    #[error(transparent)]
    Storage(#[from] StorageError),
    #[doc = r" A stored or requested value violated the rate domain model."]
    #[error(transparent)]
    Model(#[from] ModelError),
    #[doc = r" The rate server endpoint was rejected."]
    #[error(transparent)]
    Endpoint(#[from] EndpointError),
    #[doc = r" No pairs, too many pairs, or a duplicate pair was requested."]
    #[error("tracked pairs must be between one and {max} distinct pairs")]
    InvalidPairs {
        #[doc = r" Largest accepted pair count."]
        max: usize,
    },
}
