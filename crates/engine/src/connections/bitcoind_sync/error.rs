#![doc = "`BitcoindSyncError`: safe failure of a Bitcoin Core archive sync."]

use clams_source::bitcoin_rpc::DecodeError;
use clams_storage_sqlite::api::StorageError;

#[doc = "Safe failure of a Bitcoin Core archive sync; nothing here carries payloads, scripts or secrets."]
#[derive(Debug, thiserror::Error)]
pub(crate) enum BitcoindSyncError {
    #[doc = "The Bitcoin Core request failed."]
    #[error("Bitcoin Core request failed: {0}")]
    Transport(#[from] clams_bitcoind::Error),
    #[doc = "Bitcoin Core answered with a non-success HTTP status."]
    #[error("Bitcoin Core answered HTTP {0}; check the RPC cookie and endpoint")]
    HttpStatus(u16),
    #[doc = "A response could not be decoded or carried a JSON-RPC error."]
    #[error("Bitcoin Core response was invalid: {0}")]
    Decode(#[from] DecodeError),
    #[doc = "Bitcoin Core answered a request with a different kind of response."]
    #[error("Bitcoin Core answered a request with an unexpected response")]
    Rejected,
    #[doc = "A value was outside the range the archive stores."]
    #[error("Bitcoin Core returned a value outside the supported range: {0}")]
    OutOfRange(#[from] std::num::TryFromIntError),
    #[doc = "The plan could not derive the requested scripts."]
    #[error("script derivation failed: {0}")]
    Derive(#[from] crate::connections::chain_sync::DeriveError),
    #[doc = "The plan names a member it does not have."]
    #[error("script derivation named an unknown member")]
    Derivation,
    #[doc = "The stored scan position could not be read back."]
    #[error("the stored Bitcoin Core scan position is malformed; sync with --full to scan again")]
    Cursor,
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
