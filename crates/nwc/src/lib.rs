#![doc = "Bounded cryptographic boundary for the reviewed read-only Nostr Wallet Connect profile. It accepts only the `get_info`, `get_balance`, `list_transactions` and `lookup_payment` requests modeled by `clams_source::nwc`. `RelayEndpoint` and the relay record types are available without network features; the `relay` feature adds one bounded WSS session in which `prepare` returns the exact signed request before `send_prepared` publishes it."]
mod authorize;
mod config;
mod error;
mod events;
mod pairing;
mod prepare;
mod records;
#[cfg(feature = "relay")]
pub mod relay;

pub use authorize::{AuthorizedReadOnlyConnection, authorize_read_only};
pub use config::{NwcCredential, NwcPublicConfig};
pub use error::NwcError;
pub use events::{read_info_event, read_response};
pub use pairing::NwcPairing;
pub use prepare::{prepare_get_info, prepare_request};
pub use records::{DecryptedResponse, InfoEvent, PreparedAuthority, PreparedRequest};

mod relay_call_failure;
mod relay_records;
pub use relay_call_failure::RelayCallFailure;
pub use relay_records::{
    BootstrapExchange, CompletedRelayCall, PreparedRelayRequest, RelayTransportReceipt,
};
