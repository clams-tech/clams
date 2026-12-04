#![doc = "`ElectrumSyncError`: safe failure of an Electrum archive sync."]

use clams_source::electrum::DecodeError;
use clams_storage_sqlite::api::StorageError;

#[doc = "Safe failure of an Electrum archive sync; nothing here carries payloads, scripts or secrets."]
#[non_exhaustive]
#[derive(Debug, thiserror::Error)]
pub enum ElectrumSyncError {
    #[doc = "The Electrum session failed."]
    #[error("Electrum session failed: {0}")]
    Transport(#[from] clams_electrum::Error),
    #[doc = "A response could not be decoded."]
    #[error("Electrum response was invalid: {0}")]
    Decode(#[from] DecodeError),
    #[doc = "The server answered a request with a JSON-RPC error."]
    #[error("Electrum rejected a request")]
    Rejected,
    #[doc = "The server answered with a different number of responses than requests."]
    #[error("Electrum answered {actual} of {expected} pipelined requests")]
    ResponseCount {
        #[doc = "Requests sent."]
        expected: usize,
        #[doc = "Responses received."]
        actual: usize,
    },
    #[doc = "A value was outside the range the archive stores."]
    #[error("Electrum returned a value outside the supported range: {0}")]
    OutOfRange(#[from] std::num::TryFromIntError),
    #[doc = "A hexadecimal value was malformed."]
    #[error("Electrum returned malformed hexadecimal: {0}")]
    Hex(#[from] bitcoin::hex::HexToBytesError),
    #[doc = "The server returned transaction bytes that do not decode."]
    #[error("Electrum returned an undecodable transaction: {0}")]
    Transaction(#[from] bitcoin::consensus::encode::Error),
    #[doc = "A response envelope was malformed."]
    #[error("Electrum returned a malformed envelope: {0}")]
    Json(#[from] serde_json::Error),
    #[doc = "The plan could not derive the requested scripts."]
    #[error("script derivation failed: {0}")]
    Derive(#[from] crate::connections::chain_sync::DeriveError),
    #[doc = "The sync request carried a zero or oversized per-round script count."]
    #[error("scripts per round must be between one and the pipeline maximum")]
    InvalidLimits,
    #[doc = "The archive refused a read or checkpoint."]
    #[error("archive storage failed: {0}")]
    Storage(#[from] StorageError),
}
