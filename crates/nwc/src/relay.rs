#![doc = r" Bounded single-relay read-only NWC transport."]
#![doc = r""]
#![doc = r" The transport selects one configured WSS relay, establishes one exclusive"]
#![doc = r" session, and exposes only the closed request surface from `clams-source`."]
#![doc = r" The transport is a fetch effect, not wallet authority: one relay index per attempt, no redirects and explicit deadlines, cancellation and wire budgets."]

mod budget;
mod config;
mod connect;
mod dns;
mod error;
mod exchange;
mod exchange_state;
mod info;
mod model;
mod protocol;
mod session;
mod tls;
mod wire;


pub use config::{
    AdditionalRootPem, MAX_ADDITIONAL_ROOT_PEM_BYTES, RelayConnectRequest, RelaySelection,
    RelaySet, RelaySettings, RelayTrust,
};
pub use connect::connect_relay;
pub use error::{RelayCallFailure, RelayConfigError, RelayConnectFailure, RelayConnectFailureKind};
pub use model::{
    BootstrapExchange, CompletedRelayCall, PreparedRelayRequest, RelayCallRequest,
    RelayPrepareRequest, RelaySendRequest, RelayTransportReceipt,
};
pub use session::NwcRelaySession;

#[doc = r" Maximum accepted WebSocket frame and assembled-message size."]
pub const MAX_WEBSOCKET_MESSAGE_BYTES: usize = 128 * 1024;
