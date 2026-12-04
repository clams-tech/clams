#![doc = "`LiquidSyncError`: safe failure of a Liquid archive sync."]

use clams_storage_sqlite::api::StorageError;

#[doc = "Safe failure of a Liquid archive sync; nothing here carries payloads, scripts or secrets."]
#[non_exhaustive]
#[derive(Debug, thiserror::Error)]
pub enum LiquidSyncError {
    #[doc = "A configured output could not be opened within its supported descriptor profile."]
    #[error("Liquid wallet output could not be opened: {0}")]
    Opening(#[source] clams_liquid_wallet::UnblindError),
    #[doc = "The Electrum session failed."]
    #[error("Liquid Electrum session failed: {0}")]
    Transport(#[from] clams_electrum::Error),
    #[doc = "A history or status response could not be decoded."]
    #[error("Liquid Electrum response was invalid: {0}")]
    Decode(#[from] clams_source::electrum::DecodeError),
    #[doc = "A header response could not be decoded."]
    #[error("Liquid Electrum header was invalid: {0}")]
    Header(#[from] clams_source::liquid_electrum::DecodeError),
    #[doc = "The Esplora session failed."]
    #[error("Liquid Esplora session failed: {0}")]
    EsploraTransport(#[from] clams_esplora::Error),
    #[doc = "An Esplora response could not be decoded."]
    #[error("Liquid Esplora response was invalid: {0}")]
    EsploraDecode(#[from] clams_source::liquid_esplora::DecodeError),
    #[doc = "Esplora answered a request with a non-success status."]
    #[error("Liquid Esplora answered with HTTP status {status}")]
    Status {
        #[doc = "The HTTP status."]
        status: u16,
    },
    #[doc = "The server answered a request with a JSON-RPC error."]
    #[error("Liquid Electrum rejected a request")]
    Rejected,
    #[doc = "The server answered with a different number of responses than requests."]
    #[error("Liquid Electrum answered {actual} of {expected} pipelined requests")]
    ResponseCount {
        #[doc = "Requests sent."]
        expected: usize,
        #[doc = "Responses received."]
        actual: usize,
    },
    #[doc = "A value was outside the range the archive stores."]
    #[error("Liquid Electrum returned a value outside the supported range: {0}")]
    OutOfRange(#[from] std::num::TryFromIntError),
    #[doc = "A hexadecimal value was malformed."]
    #[error("Liquid Electrum returned malformed hexadecimal: {0}")]
    Hex(#[from] bitcoin::hex::HexToBytesError),
    #[doc = "A response envelope was malformed."]
    #[error("Liquid Electrum returned a malformed envelope: {0}")]
    Json(#[from] serde_json::Error),
    #[doc = "A transaction could not be parsed to find its input parents."]
    #[error("Liquid Electrum returned a malformed transaction: {0}")]
    Transaction(#[from] elements::encode::Error),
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
    #[doc = "The source's network is neither Liquid mainnet nor testnet and the settings name no policy asset."]
    #[error(
        "the Liquid network's policy asset is unknown; add policy_asset to the connection configuration"
    )]
    UnknownPolicyAsset,
    #[doc = "The source's block 0 is not the genesis stored at the connection's first sync."]
    #[error("the Liquid source serves genesis {served}, not the stored genesis {stored}")]
    NetworkMismatch {
        #[doc = "Genesis stored at the connection's first sync."]
        stored: elements::BlockHash,
        #[doc = "Genesis the source serves now."]
        served: elements::BlockHash,
    },
    #[doc = "The archive refused a read or checkpoint."]
    #[error("archive storage failed: {0}")]
    Storage(#[from] StorageError),
}
