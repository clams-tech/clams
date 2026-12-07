#![doc = r" Explicit, bounded, read-only LND fetch."]
#![doc = r""]
#![doc = r" The existing [`Client`] is a synchronous REST adapter: it retains exact HTTP"]
#![doc = r" status and response bytes for the `lnd_rest` decoder. Call it from a"]
#![doc = r" synchronous thread, not an async executor. The separate [`grpc`] module is"]
#![doc = r" an async direct-gRPC adapter using pinned `lnd-rs` protobuf clients. It"]
#![doc = r" retains exact uncompressed protobuf message bytes, **not REST JSON**. Its"]
#![doc = r" response cannot be passed to `clams_source::lnd_rest::decode_response`;"]
#![doc = r" durable gRPC source decoding, engine sync and journal processing are not"]
#![doc = r" yet connected. Both clients validate narrowly supported read-only macaroon"]
#![doc = r" authority before making requests."]

mod endpoint;
pub mod grpc;
mod macaroon;
mod tls;
mod transport;

pub use clams_source::lnd_rest::MAX_RESPONSE_BYTES;
pub use endpoint::{Endpoint, Limits, Trust};
pub use macaroon::{
    LndAuthorityError, LndBakeMacaroonCommand, LndDisallowedPermission, LndMacaroonCredential,
    LndMacaroonError, LndMissingPermissions,
};
pub use transport::{Client, Error, Response, RestAccess};

#[doc = r" Maximum accepted binary macaroon file length."]
pub const MAX_LND_MACAROON_BYTES: usize = 16 * 1024;
#[doc = r" Maximum accepted explicit PEM trust bundle length."]
pub const MAX_LND_TLS_PEM_BYTES: usize = 64 * 1024;

pub(crate) fn is_onion_host(host: &str) -> bool {
    let unbracketed = host
        .strip_prefix('[')
        .and_then(|inner| inner.strip_suffix(']'))
        .unwrap_or(host);
    clams_source::proxy::is_onion(unbracketed.trim_end_matches('.'))
}
