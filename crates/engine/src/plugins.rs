#![doc = r" Connector and report plugins installed on this machine under `<directory>/<id>/<version>.wasm` beside its `<version>.toml` manifest, with fetched licenses under `<directory>/<id>/licenses/`: install, list, remove, license, and load each at most once per run."]

mod error;
mod files;
mod installed;
mod license;
mod package;
mod report;
mod signature;
mod source;
mod usage;

pub use clams_plugin_host::{
    License, LicenseRequirement, LicenseScope, LicenseServer, Manifest, OptionValue, Origin,
    PluginKind, PluginOption, PluginVersion, ReportFile, ReportOutput, ReportPlugin,
};
pub use error::PluginStoreError;
pub use installed::{
    InstalledPlugin, InstalledPlugins, installed_plugin, installed_plugins, installed_report,
    remove_plugin,
};
pub use license::{
    FetchedLicense, LICENSE_PATH, LICENSES_DIRECTORY, LicenseFetchError, LicenseTerm,
    MAX_LICENSE_KEY_BYTES, MAX_LICENSE_RESPONSE_BYTES, fetch_license, fetch_plugin_license,
    required_license, store_license, stored_license,
};
pub use package::PluginPackage;
pub use report::{
    ExportedNetwork, ExportedReport, PolicyInForce, ReportExportError, ReportExportRequest,
    check_options, check_policy, plugin_tax_year,
};
pub use signature::{PublisherKey, SIGNATURE_EXTENSION, Signer, admit};
pub use source::{PluginSource, RemotePlugin};
