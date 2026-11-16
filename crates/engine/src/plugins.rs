#![doc = r" Connector plugins installed on this machine under `<directory>/<id>/<version>.wasm` beside its `<version>.toml` manifest: install, list, remove, and load each at most once per run."]

mod error;
mod files;
mod installed;
mod package;
mod signature;
mod source;
mod usage;

pub use clams_plugin_host::{Manifest, Origin, PluginVersion};
pub use error::PluginStoreError;
pub use installed::{InstalledPlugin, InstalledPlugins, installed_plugins, remove_plugin};
pub use package::PluginPackage;
pub use signature::{PublisherKey, SIGNATURE_EXTENSION, Signer, admit};
pub use source::{PluginSource, RemotePlugin};
