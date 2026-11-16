#![doc = r" Sandboxed host for connector plugins: WebAssembly components of the `clams:connector@1.0.0` world."]
#![doc = r""]
#![doc = r" A plugin gets its credential, its cursor, the sync mode and the current time, and one"]
#![doc = r" import: `clams:connector/http`, which reaches only the HTTPS origins its manifest approved"]
#![doc = r" at install, never follows redirects, and bounds each request through `clams-http`. Every"]
#![doc = r" call runs in a fresh store bounded in wall time and memory. The plugin never sees the book;"]
#![doc = r" what it returns is validated into managed-balance activities and a plugin checkpoint, or"]
#![doc = r" rejected whole. A plugin also starts, polls and revokes the authorization that issues its"]
#![doc = r" credential; the page it asks the user to open must be on an approved origin. The world is in"]
#![doc = r" `wit/connector.wit`. Call it from a synchronous thread."]

mod authorization;
mod error;
mod fetch;
mod input;
mod limits;
mod manifest;
mod output;
mod plugin;
mod sandbox;
mod wit;

pub use authorization::{
    AccountKey, AuthorizationStart, AuthorizationStatus, MAX_AUTHORIZATION_URL_BYTES,
    MAX_POLL_STATE_BYTES, PollState,
};
pub use error::{MAX_PLUGIN_MESSAGE_BYTES, PluginError};
pub use input::{Credential, PageRequest, SyncMode};
pub use limits::{
    HTTP_CEILING, HostLimits, LimitsError, MAX_CALL_WALL_TIME, MAX_COMPONENT_BYTES,
    MAX_MEMORY_BYTES, MAX_REQUEST_TIMEOUT, MAX_RESPONSE_BYTES, MAX_TABLE_ELEMENTS,
};
pub use manifest::{
    CONNECTOR_WORLD, MAX_MANIFEST_BYTES, MAX_ORIGINS, MAX_PUBLISHER_BYTES, Manifest, ManifestError,
    Origin, PluginVersion,
};
pub use output::{CatalogueAsset, Page};
pub use plugin::Plugin;
