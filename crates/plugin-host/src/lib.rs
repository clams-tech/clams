#![doc = r" Sandboxed host for Clams plugins: WebAssembly components of the `clams:connector@1.0.0` world and the `clams:report@1.0.0` world."]
#![doc = r""]
#![doc = r" A connector plugin gets its credential, its cursor, the sync mode and the current time, and"]
#![doc = r" one import: `clams:connector/http`, which reaches only the HTTPS origins its manifest approved"]
#![doc = r" at install, plus the endpoint a connection configures when the manifest sets"]
#![doc = r" `user_endpoint = true`, never follows redirects, and bounds each request through `clams-http`. The"]
#![doc = r" plugin never sees the book; what it returns is validated into managed-balance activities and a"]
#![doc = r" plugin checkpoint, or rejected whole. It also starts, polls and revokes the authorization that"]
#![doc = r" issues its credential; the page it asks the user to open must be on an approved origin."]
#![doc = r""]
#![doc = r" A plugin of either world whose manifest declares `[license]` also gets the [`License`] the host"]
#![doc = r" fetched from that license server, passed unverified: the plugin verifies it."]
#![doc = r""]
#![doc = r" A report plugin imports nothing, so it cannot contact any host. It gets one tax year of"]
#![doc = r" realized gains, rows labelled with its manifest's holding-period terms, and returns text files"]
#![doc = r" and a document, both validated before the caller writes them."]
#![doc = r""]
#![doc = r" Every call runs in a fresh store bounded in wall time and memory. The worlds are in `wit/`,"]
#![doc = r" and [`World`] holds the versioning policy. Call plugins from a synchronous thread."]

mod authorization;
mod connection;
mod error;
mod fetch;
mod input;
mod license;
mod limits;
mod manifest;
mod output;
mod plugin;
mod report;
mod runner;
mod sandbox;
mod wit;

pub use authorization::{
    AuthorizationStart, AuthorizationStatus, MAX_AUTHORIZATION_URL_BYTES, MAX_POLL_STATE_BYTES,
    PollState,
};
pub use clams_ledger::CancellationToken;
pub use connection::{ConnectorInput, ConnectorSettingsError, EndpointError, UserEndpoint};
pub use error::{MAX_PLUGIN_MESSAGE_BYTES, PluginError, redacted};
pub use fetch::MAX_BATCH_REQUESTS;
pub use input::{
    Credential, MAX_ROTATED_CREDENTIAL_BYTES, MAX_SESSION_STATE_BYTES, PageRequest, SyncMode,
};
pub use license::{License, LicenseError, MAX_LICENSE_MESSAGE_BYTES, MAX_LICENSE_SIGNATURE_BYTES};
pub use limits::{
    HTTP_CEILING, HostLimits, LimitsError, MAX_CALL_WALL_TIME, MAX_COMPONENT_BYTES,
    MAX_MEMORY_BYTES, MAX_REQUEST_BODY_BYTES, MAX_REQUEST_TIMEOUT, MAX_RESPONSE_BYTES,
    MAX_TABLE_ELEMENTS,
};
pub use manifest::{
    CONNECTOR_WORLD, Declared, LicenseRequirement, LicenseScope, LicenseServer, MAX_CHOICE_BYTES,
    MAX_CURRENCIES, MAX_LOT_METHODS, MAX_MANIFEST_BYTES, MAX_OPTION_CHOICES,
    MAX_OPTION_DESCRIPTION_BYTES, MAX_OPTION_ITEMS, MAX_OPTION_NAME_BYTES, MAX_OPTION_TEXT_BYTES,
    MAX_OPTIONS, MAX_ORIGINS, MAX_PUBLISHER_BYTES, Manifest, ManifestError, OptionDeclaration,
    OptionDeclarationError, OptionError, OptionKind, OptionValue, Origin, PluginKind, PluginOption,
    PluginVersion, REPORT_WORLD, ReportDataset, ReportRequirements, STREAMING_REPORT_WORLD, World,
};
pub use output::{CatalogueAsset, Outcome, Page};
pub use plugin::{Plugin, RemapBatch};
pub use report::{
    MAX_FILE_NAME_BYTES, MAX_REPORT_FILE_BYTES, MAX_REPORT_FILES, REPORT_MEDIA_TYPES,
    ReportAcquisition, ReportBalanceSheet, ReportBalanceSheetRow, ReportConnection,
    ReportConnectionHolding, ReportFile, ReportHeader, ReportHoldingLot, ReportHoldings,
    ReportJournalRow, ReportLightningPnl, ReportNetwork, ReportNetworkSummary, ReportOutput,
    ReportPlugin, ReportRequest, ReportRow, ReportUnusedDesignation, StreamingReportSession,
};
pub use sandbox::CallControl;
