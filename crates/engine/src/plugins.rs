#![doc = r" Connector and report plugins installed on this machine under `<directory>/<id>/<version>.wasm` beside its `<version>.toml` manifest: install, list, remove, and load each at most once per run."]

mod error;
mod files;
mod installed;
mod package;
mod receipt;
mod report;
mod signature;
mod source;
mod usage;

pub use clams_plugin_host::{
    Manifest, OptionValue, Origin, PluginKind, PluginOption, PluginVersion, ReportFile,
    ReportOutput, ReportPlugin, ReportReceipt,
};
pub use error::PluginStoreError;
pub use installed::{
    InstalledPlugin, InstalledPlugins, installed_plugins, installed_report, remove_plugin,
};
pub use package::PluginPackage;
pub use receipt::{
    MAX_RECEIPT_RESPONSE_BYTES, RECEIPT_PATH, ReceiptError, fetch_receipt, receipt_url,
};
pub use report::{
    ExportedNetwork, ExportedReport, PolicyInForce, ReportExportError, ReportExportRequest,
    check_options, check_policy, plugin_tax_year,
};
pub use signature::{PublisherKey, SIGNATURE_EXTENSION, Signer, admit};
pub use source::{PluginSource, RemotePlugin};
