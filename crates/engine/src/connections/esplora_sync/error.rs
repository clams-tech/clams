#![doc = "`EsploraSyncError`: safe failure of an Esplora archive sync."]

use clams_source::esplora::DecodeError;
use clams_storage_sqlite::api::StorageError;

use crate::connections::chain_sync::DeriveError;

#[doc = "Safe failure of an Esplora archive sync; nothing here carries payloads, scripts or secrets."]
#[non_exhaustive]
#[derive(Debug, thiserror::Error)]
pub enum EsploraSyncError {
    #[doc = "The HTTP request failed."]
    #[error("Esplora request failed: {0}")]
    Transport(#[from] clams_esplora::Error),
    #[doc = "A response could not be decoded."]
    #[error("Esplora response was invalid: {0}")]
    Decode(#[from] DecodeError),
    #[doc = "The server answered a request with a non-success HTTP status."]
    #[error("Esplora answered HTTP {status}")]
    Status {
        #[doc = "The HTTP status code."]
        status: u16,
    },
    #[doc = "The server answered with a response of another kind than the request."]
    #[error("Esplora answered a request with an unexpected response")]
    Unexpected,
    #[doc = "A confirmed history entry lacked its block height, hash or time."]
    #[error("Esplora reported a confirmed transaction without block coordinates")]
    MissingCoordinates,
    #[doc = "A value was outside the range the archive stores."]
    #[error("Esplora returned a value outside the supported range: {0}")]
    OutOfRange(#[from] std::num::TryFromIntError),
    #[doc = "The plan could not derive the requested scripts."]
    #[error("script derivation failed: {0}")]
    Derive(#[from] DeriveError),
    #[doc = "The sync request carried a zero script or request count."]
    #[error("scripts per round and requests in flight must be at least one")]
    InvalidLimits,
    #[doc = "A single all-or-nothing checkpoint would exceed its row bound."]
    #[error("{resource} exceeds the checkpoint limit of {limit} (got {actual})")]
    LimitExceeded {
        #[doc = "Name of the bounded resource."]
        resource: &'static str,
        #[doc = "Largest accepted count."]
        limit: usize,
        #[doc = "Count that was attempted."]
        actual: usize,
    },
    #[doc = "The archive refused a read or checkpoint."]
    #[error("archive storage failed: {0}")]
    Storage(#[from] StorageError),
}
