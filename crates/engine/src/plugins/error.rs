#![doc = r" Why installing, listing, removing or loading an installed plugin failed."]

use std::path::PathBuf;

use clams_journal::plugin::PluginId;
use clams_plugin_host::{LicenseError, LimitsError, ManifestError, PluginError, PluginKind};

#[doc = r" A plugin directory, package or installed plugin that could not be used. Messages name the"]
#[doc = r" plugin and the path, never a credential."]
#[derive(Debug, thiserror::Error)]
pub enum PluginStoreError {
    #[doc = r" No version of the plugin is installed."]
    #[error(
        "plugin {plugin} is not installed; install it with `clams-cli plugin install <plugin>`"
    )]
    NotInstalled {
        #[doc = r" The plugin a connection or command named."]
        plugin: PluginId,
    },
    #[doc = r" A connection names a plugin that is not a connector."]
    #[error(
        "plugin {plugin} is a {kind} plugin, not a connector; a plugin connection must use a connector plugin (see plugin list)"
    )]
    NotConnector {
        #[doc = r" The plugin."]
        plugin: PluginId,
        #[doc = r" The plugin's kind."]
        kind: PluginKind,
    },
    #[doc = r" A report command names a plugin that is not a report plugin."]
    #[error(
        "plugin {plugin} is a {kind} plugin, not a report plugin; report export needs a report plugin (see plugin list)"
    )]
    NotReport {
        #[doc = r" The plugin."]
        plugin: PluginId,
        #[doc = r" The plugin's kind."]
        kind: PluginKind,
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
    #[doc = r" A plugin or registry URL is not usable."]
    #[error(
        "plugin URL {url} must be https:// (or http:// to a loopback address) ending in NAME.wasm or NAME.toml, with no query, fragment or user"
    )]
    Source {
        #[doc = r" The rejected URL."]
        url: String,
    },
    #[doc = r" A plugin file could not be downloaded."]
    #[error("could not download {url}: {source}")]
    Download {
        #[doc = r" The file's URL."]
        url: String,
        #[doc = r" The transport failure."]
        #[source]
        source: clams_http::Error,
    },
    #[doc = r" A plugin file's server answered with something other than 200 OK."]
    #[error("could not download {url}: the server answered HTTP {status}")]
    DownloadStatus {
        #[doc = r" The file's URL."]
        url: String,
        #[doc = r" The HTTP status."]
        status: u16,
    },
    #[doc = r" A publisher key is not a minisign public key."]
    #[error("publisher key {key} is not a minisign public key: {reason}")]
    PublisherKey {
        #[doc = r" The rejected key text."]
        key: String,
        #[doc = r" Why it was rejected."]
        reason: String,
    },
    #[doc = r" A signed plugin's signatures are missing or invalid."]
    #[error("plugin {plugin} is not validly signed: {reason}; nothing was installed")]
    Signature {
        #[doc = r" The plugin."]
        plugin: PluginId,
        #[doc = r" What failed."]
        reason: String,
    },
    #[doc = r" A plugin component's SHA-256 digest does not match `component_sha256` in its manifest."]
    #[error(
        "plugin {plugin} component SHA-256 {actual} does not match manifest component_sha256 {expected}; nothing was installed"
    )]
    ComponentDigest {
        #[doc = r" The plugin."]
        plugin: PluginId,
        #[doc = r" The digest declared in the manifest."]
        expected: String,
        #[doc = r" The digest of the component bytes."]
        actual: String,
    },
    #[doc = r" A source that demands a publisher served a plugin not signed by it."]
    #[error(
        "plugin {plugin} must be signed by {required}, but this version is {found}; nothing was installed"
    )]
    PublisherRequired {
        #[doc = r" The plugin."]
        plugin: PluginId,
        #[doc = r" The publisher the source demands."]
        required: super::PublisherKey,
        #[doc = r" Who signed what was served."]
        found: String,
    },
    #[doc = r" A plugin pinned to a publisher was offered a version not signed by that publisher."]
    #[error(
        "plugin {plugin} is pinned to publisher {pinned}, but this version is {found}; nothing was installed. If you trust the new publisher, run plugin remove and then plugin install"
    )]
    PublisherChanged {
        #[doc = r" The plugin."]
        plugin: PluginId,
        #[doc = r" The installed plugin's publisher."]
        pinned: super::PublisherKey,
        #[doc = r" Who signed what was offered."]
        found: String,
    },
    #[doc = r" The plugin's manifest declares `[license]` and no license is stored for the call."]
    #[error(
        "plugin {plugin} needs a license from {server}; buy one from its publisher, then run clams-cli plugin license fetch --plugin {plugin}{} --key-file FILE",
        tax_year_flag(*tax_year)
    )]
    LicenseRequired {
        #[doc = r" The plugin."]
        plugin: PluginId,
        #[doc = r" The license server its manifest names."]
        server: String,
        #[doc = r" The tax year the license must cover; `None` for a period license."]
        tax_year: Option<i32>,
    },
    #[doc = r" A stored license file is not a license."]
    #[error("stored license {} is unusable ({source}); fetch it again with clams-cli plugin license fetch", path.display())]
    License {
        #[doc = r" The license's message file."]
        path: PathBuf,
        #[doc = r" What is wrong with it."]
        #[source]
        source: LicenseError,
    },
    #[doc = r" The component could not be loaded into the sandbox."]
    #[error(transparent)]
    Plugin(#[from] PluginError),
    #[doc = "The package files do not match the manifest's kind."]
    #[error(
        "plugin {plugin} has the wrong payload for a {kind} package; reinstall from its publisher"
    )]
    PayloadMismatch {
        #[doc = "The plugin's ID."]
        plugin: PluginId,
        #[doc = "The kind declared in the manifest."]
        kind: PluginKind,
    },
    #[doc = "The CSV template's Custom mapping did not pass the importer validation."]
    #[error("plugin {plugin} has an invalid Custom CSV mapping: {source}")]
    CsvMapping {
        #[doc = "The CSV template."]
        plugin: PluginId,
        #[doc = "The mapping error from the Custom importer."]
        #[source]
        source: clams_source::custom::CustomMappingError,
    },
    #[doc = r" The sandbox's production bounds are inconsistent."]
    #[error(transparent)]
    Limits(#[from] LimitsError),
}

fn tax_year_flag(tax_year: Option<i32>) -> String {
    tax_year.map_or_else(String::new, |year| format!(" --tax-year {year}"))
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
