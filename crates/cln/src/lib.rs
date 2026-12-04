#![doc = r" Explicit, bounded, read-only Core Lightning REST and Commando fetch."]
#![doc = r""]
#![doc = r" The adapter validates read-only rune method authority before building a"]
#![doc = r" client. It returns exact HTTP evidence before semantic decoding. Call this"]
#![doc = r" synchronous client from a synchronous thread, never directly from an async"]
#![doc = r" executor."]

mod commando;
mod endpoint;
mod rune;
mod transport;

pub use clams_source::cln_rest::MAX_RESPONSE_BYTES;
pub use commando::{
    CommandoAccess, CommandoClient, CommandoEndpoint, CommandoError, CommandoResponse,
    MAX_COMMANDO_FRAGMENT_BYTES, MAX_COMMANDO_FRAGMENTS,
};
pub use endpoint::{Endpoint, Limits, Trust};
pub use rune::{
    ClnAuthorityError, ClnCreateRuneCommand, ClnMissingMethods, ClnRuneCredential, ClnRuneError,
};
pub use transport::{Client, Error, Response, RestAccess};

#[doc = r" Maximum accepted encoded rune length."]
pub const MAX_CLN_RUNE_BASE64_BYTES: usize = 4096;
#[doc = r" Maximum accepted additional TLS CA bundle."]
pub const MAX_CLN_TLS_PEM_BYTES: usize = 64 * 1024;
#[doc = r" Maximum number of rune restrictions."]
pub const MAX_CLN_RUNE_RESTRICTIONS: usize = 64;
#[doc = r" Maximum alternatives in one rune restriction."]
pub const MAX_CLN_RUNE_ALTERNATIVES: usize = 16;
#[doc = r" Maximum rune field length."]
pub const MAX_CLN_RUNE_FIELD_BYTES: usize = 128;
#[doc = r" Maximum rune value length."]
pub const MAX_CLN_RUNE_VALUE_BYTES: usize = 512;

pub(crate) fn is_onion_host(host: &str) -> bool {
    let unbracketed = host
        .strip_prefix('[')
        .and_then(|inner| inner.strip_suffix(']'))
        .unwrap_or(host);
    clams_source::proxy::is_onion(unbracketed.trim_end_matches('.'))
}
