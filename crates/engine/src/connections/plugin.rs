#![doc = r" Plugin connections: authorizing them through their plugin, saving and revoking the issued credential, their endpoint, CA and options, and the sync session that pages a connector plugin into checkpoints."]

mod authorize;
mod credential;
mod session;
mod settings;
mod setup;

pub use authorize::{
    AUTHORIZATION_POLL_INTERVAL, AuthorizationOutcome, PendingAuthorization,
    PluginAuthorizationError, PreviousRevocation, Revocation,
};
pub(crate) use credential::printable;
pub use credential::{MAX_PLUGIN_SECRET_BYTES, PluginConnectionError};
pub use session::PluginSyncStats;
pub(crate) use session::{PluginSession, PluginSyncError};
pub(crate) use settings::admit;
pub use settings::{PluginSetup, PluginSetupError};
