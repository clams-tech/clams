#![doc = r" Bounded Bitcoin Core JSON-RPC types. Transport and persistence stay outside this crate."]
mod block_batch;
mod decode;
mod endpoint;
mod missing;
mod request;
pub use block_batch::{BlockTransaction, VerboseBlock, decode_block_batch, split_batch};
pub use decode::{
    BlockFilterIndex, DecodeError, DecodedResponse, MAX_TRANSIENT_RESPONSE_BYTES, Response,
    ScanBlocks, TransactionBlock, TransactionDetail, decode_response,
};
pub use endpoint::{
    BitcoinRpcEndpoint, BitcoinRpcEndpointError, MAX_BITCOIN_RPC_COOKIE_PATH_BYTES,
    MAX_BITCOIN_RPC_ENDPOINT_BYTES,
};
pub use missing::reports_missing_transaction;
pub use request::Request;
