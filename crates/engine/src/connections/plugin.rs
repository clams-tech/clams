#![doc = r" Plugin connections: authorizing them through their plugin, saving and revoking the issued credential, and the sync session that pages a connector plugin into checkpoints."]

mod authorize;
mod credential;
mod session;

pub use authorize::{
    AUTHORIZATION_POLL_INTERVAL, MAX_ACCOUNT_KEY_BYTES, PendingAuthorization,
    PluginAuthorizationError, Revocation,
};
pub(crate) use credential::printable;
pub use credential::{MAX_PLUGIN_SECRET_BYTES, PluginConnectionError};
pub use session::PluginSyncStats;
pub(crate) use session::{PluginSession, PluginSyncError};
