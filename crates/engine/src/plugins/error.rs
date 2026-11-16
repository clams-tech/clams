#![doc = r" Why installing, listing, removing or loading an installed plugin failed."]

use std::path::PathBuf;

use clams_journal::plugin::PluginId;
use clams_plugin_host::{LimitsError, ManifestError, PluginError};

#[doc = r" A plugin directory, package or installed plugin that could not be used. Messages name the"]
#[doc = r" plugin and the path, never a credential."]
#[derive(Debug, thiserror::Error)]
pub enum PluginStoreError {
    #[doc = r" No version of the plugin is installed."]
    #[error("plugin {plugin} is not installed; install it with `clams-cli plugin install <file>`")]
    NotInstalled {
        #[doc = r" The plugin a connection or command named."]
        plugin: PluginId,
    },
    #[doc = r" A file or directory could not be read or written."]
    #[error("could not {action} {}: {source}", path.display())]
    Io {
        #[doc = r" What was being done."]
        action: &'static str,
        #[doc = r" The file or directory."]
        path: PathBuf,
        #[doc = r" The operating-system error."]
        #[source]
        source: std::io::Error,
    },
    #[doc = r" A file is larger than its bound."]
    #[error("{} is larger than {maximum} bytes", path.display())]
    TooLarge {
        #[doc = r" The file."]
        path: PathBuf,
        #[doc = r" The bound in bytes."]
        maximum: usize,
    },
    #[doc = r" A manifest is not valid UTF-8 text."]
    #[error("plugin manifest {} is not UTF-8 text", path.display())]
    ManifestText {
        #[doc = r" The manifest file."]
        path: PathBuf,
        #[doc = r" The decoding error."]
        #[source]
        source: std::string::FromUtf8Error,
    },
    #[doc = r" A manifest is invalid."]
    #[error("plugin manifest {} is invalid: {source}", path.display())]
    Manifest {
        #[doc = r" The manifest file."]
        path: PathBuf,
        #[doc = r" Why it was rejected."]
        #[source]
        source: ManifestError,
    },
    #[doc = r" An installed manifest names another plugin or version than its path."]
    #[error("installed plugin files at {} do not match their manifest; install the plugin again", path.display())]
    Mismatch {
        #[doc = r" The installed manifest."]
        path: PathBuf,
    },
    #[doc = r" The component could not be loaded into the sandbox."]
    #[error(transparent)]
    Plugin(#[from] PluginError),
    #[doc = r" The sandbox's production bounds are inconsistent."]
    #[error(transparent)]
    Limits(#[from] LimitsError),
}

impl PluginStoreError {
    pub(super) fn io(
        action: &'static str,
        path: &std::path::Path,
    ) -> impl FnOnce(std::io::Error) -> Self {
        let path = path.to_path_buf();
        move |source| Self::Io {
            action,
            path,
            source,
        }
    }
}
