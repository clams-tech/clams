#![doc = r" Installed connectors, report plugins and data-only CSV templates: package validation, publisher pinning, updates, licenses and loading."]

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
    PluginKind, PluginOption, PluginVersion, ReportDataset, ReportFile, ReportOutput, ReportPlugin,
    ReportRequirements,
};
pub use error::PluginStoreError;
pub use installed::{
    InstalledPlugin, InstalledPlugins, installed_plugin, installed_plugins, installed_report,
    plugin_directory_exists, remove_plugin,
};
pub use license::{
    FetchedLicense, LICENSE_LOGIN_POLL_PATH, LICENSE_LOGIN_START_PATH, LICENSE_PATH,
    LICENSES_DIRECTORY, LicenseClaims, LicenseFetchError, LicenseLoginStart, LicenseTerm,
    LicenseValidity, MAX_LICENSE_KEY_BYTES, MAX_LICENSE_RESPONSE_BYTES, StoredLicenseInfo,
    begin_license_login, fetch_license, fetch_plugin_license, list_stored_licenses,
    parse_license_claims, poll_license_login, required_license, store_license, stored_license,
};
pub use package::PluginPackage;
pub use report::{
    ExportedNetwork, ExportedReport, PolicyInForce, ReportExportError, ReportExportRequest,
    check_currency, check_options, check_policy, plugin_tax_year,
};
pub use signature::{PublisherKey, SIGNATURE_EXTENSION, Signer, admit};
pub use source::{PluginSource, RemotePlugin};
