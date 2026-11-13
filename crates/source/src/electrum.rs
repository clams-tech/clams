#![doc = r" Bounded Electrum protocol types. Transport and persistence stay outside this crate."]
mod decode;
mod endpoint;
mod missing;
mod request;
pub(crate) mod rpc;
pub use decode::{
    DecodeError, DecodedResponse, HistoryEntry, Response, decode_response, history_status,
};
pub use endpoint::{ElectrumEndpoint, ElectrumEndpointError, MAX_ELECTRUM_ENDPOINT_BYTES};
pub use missing::reports_missing_transaction;
pub use request::{MAX_SCRIPT_HISTORY_ENTRIES, Request, ScriptHash};
pub use rpc::{is_notification, response_id};

