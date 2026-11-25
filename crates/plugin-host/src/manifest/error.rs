#![doc = r" Why a plugin manifest was rejected, each reason naming the key and how to fix it."]

use super::metadata::{MAX_COMPONENT_URL_BYTES, MAX_HOMEPAGE_BYTES, SHA256_HEX_LEN};
use super::report::{MAX_CURRENCIES, MAX_LOT_METHODS, ReportDataset};
use super::{MAX_MANIFEST_BYTES, MAX_ORIGINS, MAX_PUBLISHER_BYTES};

#[doc = r" Why a manifest was rejected."]
#[derive(Debug, thiserror::Error)]
pub enum ManifestError {
    #[doc = r" The manifest is larger than [`MAX_MANIFEST_BYTES`]."]
    #[error("a plugin manifest must be at most {MAX_MANIFEST_BYTES} bytes")]
    TooLarge,
    #[doc = r" The manifest is not TOML with only the known keys."]
    #[error(
        "a plugin manifest must be TOML with the keys id, version and world, optional name, description, author, homepage, publisher, component_sha256, component_url and [license] table with exactly server and scope, origins and optionally credential_file and credential_help for a connector plugin, or lot_methods and optionally selection_scopes, loss_deferral, holding_period, tax_year_start and options for a report plugin, mapping for a CSV template, and no others"
    )]
    Syntax(#[source] toml::de::Error),
    #[doc = r" The plugin identifier is invalid."]
    #[error("the plugin manifest id is invalid")]
    Id(#[source] clams_journal::plugin::PluginIdError),
    #[doc = r" The version is not `MAJOR.MINOR.PATCH`."]
    #[error("the plugin manifest version must be MAJOR.MINOR.PATCH in decimal digits")]
    Version,
    #[doc = r" The manifest names a world that is not a Clams plugin world."]
    #[error(
        "the plugin targets world {0}, which is not a Clams plugin world; this clams-cli runs {supported}",
        supported = super::world::supported_worlds()
    )]
    World(String),
    #[doc = r" The manifest names a Clams world at a version this host does not run."]
    #[error(
        "the plugin targets world {world}, but this clams-cli runs only {supported}; update clams-cli, or install a plugin release built for a supported version"
    )]
    UnsupportedWorld {
        #[doc = r" The world as written."]
        world: String,
        #[doc = r" The versions of that world this host runs."]
        supported: String,
    },
    #[doc = r" A connector's origin list is missing, empty or longer than [`MAX_ORIGINS`]."]
    #[error("a connector plugin manifest must approve 1 to {MAX_ORIGINS} origins")]
    OriginCount,
    #[doc = r" A non-connector manifest declares file-based credentials."]
    #[error("credential_file applies only to a connector plugin")]
    ConnectorCredentialFile,
    #[doc = r" A non-connector manifest declares `user_endpoint`."]
    #[error("user_endpoint applies only to a connector plugin")]
    ConnectorUserEndpoint,
    #[doc = r" A report manifest names origins."]
    #[error(
        "a report plugin manifest must not name origins: report plugins cannot contact any host"
    )]
    ReportOrigins,
    #[doc = r" A connector manifest names a key that only report plugins use."]
    #[error("a connector plugin manifest must not name {0}; it applies only to report plugins")]
    ConnectorReportKey(&'static str),
    #[doc = "A CSV template manifest contains a key reserved for executable plugins."]
    #[error("a CSV template manifest must not name {0}; templates only provide a mapping")]
    CsvTemplateKey(&'static str),
    #[doc = "The CSV template has no mapping."]
    #[error("a CSV template manifest must supply its Custom importer JSON in mapping")]
    MissingMapping,
    #[doc = "An executable plugin manifest has a data-only mapping."]
    #[error("the mapping key applies only to a CSV template manifest")]
    MappingKind,
    #[doc = r" An origin is not a bare `https://host[:port]`."]
    #[error("plugin origin {0} must be a bare https://host[:port] with no path, query or user")]
    Origin(String),
    #[doc = r" An origin appears twice."]
    #[error("plugin origin {0} appears twice")]
    DuplicateOrigin(String),
    #[doc = r" The publisher key is empty, too long or not printable text."]
    #[error(
        "the plugin manifest publisher must be the publisher's minisign public key: 1 to {MAX_PUBLISHER_BYTES} bytes of printable ASCII"
    )]
    Publisher,
    #[doc = r" A report manifest's `lot_methods` is missing, empty or too long."]
    #[error(
        "a report plugin manifest must list 1 to {MAX_LOT_METHODS} accepted cost methods in lot_methods"
    )]
    CostMethodCount,
    #[doc = r" A `lot_methods` name is not a cost method Clams computes."]
    #[error(
        "report plugin lot method {0} is not a cost method this clams-cli computes; use the names report realized-gains --json prints as cost_method: {names}",
        names = clams_lots::CostMethod::NAMES.join(", ")
    )]
    CostMethod(String),
    #[doc = r" A cost method appears twice."]
    #[error("report plugin lot method {0} appears twice")]
    DuplicateCostMethod(String),
    #[doc = r" A report manifest's `selection_scopes` is empty or too long."]
    #[error(
        "a report plugin manifest's selection_scopes, when present, must list 1 to {} accepted selection scopes",
        clams_lots::SelectionScope::NAMES.len()
    )]
    SelectionScopeCount,
    #[doc = r" A `selection_scopes` name is not a selection scope Clams computes with."]
    #[error(
        "report plugin selection scope {0} is not one this clams-cli computes with; use the names report realized-gains --json prints as gains_policy scope: {names}",
        names = clams_lots::SelectionScope::NAMES.join(", ")
    )]
    SelectionScope(String),
    #[doc = r" A selection scope appears twice."]
    #[error("report plugin selection scope {0} appears twice")]
    DuplicateSelectionScope(String),
    #[doc = r" The `[license]` server is not a bare https origin or a literal loopback http origin."]
    #[error(
        "plugin license server {0} must be a bare https://host[:port] (or http:// to a literal loopback address) with no path, query or user"
    )]
    LicenseServer(String),
    #[doc = r" The `[license]` scope is not one the host knows."]
    #[error("plugin license scope {0} must be tax-year or period")]
    LicenseScope(String),
    #[doc = r" A connector's `[license]` covers a tax year, which a connector never has."]
    #[error(
        "a connector plugin's license scope must be period; tax-year licenses apply only to report plugins"
    )]
    ConnectorLicenseScope,
    #[doc = r" The `tax_year_start` is not a month and day every year has."]
    #[error("the report plugin manifest tax_year_start is invalid")]
    TaxYearStart(#[source] clams_reports::tax_year::TaxYearError),
    #[doc = r" The `options` declarations are invalid."]
    #[error("the report plugin manifest options are invalid")]
    Options(#[source] super::options::OptionDeclarationError),
    #[doc = r" The `[holding_period]` table is invalid."]
    #[error("the report plugin manifest holding_period is invalid")]
    HoldingPeriod(#[source] clams_reports::holding_period::HoldingPeriodError),
    #[doc = r" A metadata text field is empty, too long or contains control characters."]
    #[error(
        "the plugin manifest {field} must be 1 to {max} bytes of non-empty text without control characters"
    )]
    MetadataText {
        #[doc = r" The rejected manifest key."]
        field: &'static str,
        #[doc = r" Maximum allowed bytes."]
        max: usize,
    },
    #[doc = r" The `homepage` URL is invalid."]
    #[error(
        "plugin manifest homepage {0} must be an https:// URL of at most {MAX_HOMEPAGE_BYTES} bytes with no user info"
    )]
    Homepage(String),
    #[doc = r" A non-connector manifest declares `credential_help`."]
    #[error("credential_help applies only to a connector plugin")]
    ConnectorCredentialHelp,
    #[doc = r" The `component_sha256` field is not 64 lowercase hexadecimal characters."]
    #[error(
        "the plugin manifest component_sha256 must be {SHA256_HEX_LEN} lowercase hexadecimal characters"
    )]
    ComponentSha256,
    #[doc = r" A report manifest's `inputs` is empty or longer than the known datasets."]
    #[error(
        "a report plugin manifest's inputs, when present, must list 1 to {} datasets",
        ReportDataset::NAMES.len()
    )]
    InputDatasetCount,
    #[doc = r" An `inputs` name is not a supported dataset."]
    #[error(
        "report plugin input dataset {0} is not supported; use one of: {names}",
        names = ReportDataset::NAMES.join(", ")
    )]
    InputDataset(String),
    #[doc = r" An input dataset appears twice."]
    #[error("report plugin input dataset {0} appears twice")]
    DuplicateInputDataset(String),
    #[doc = r" A report manifest's `currencies` is empty or longer than [`MAX_CURRENCIES`]."]
    #[error(
        "a report plugin manifest's currencies, when present, must list 1 to {MAX_CURRENCIES} currency codes"
    )]
    CurrencyCount,
    #[doc = r" A `currencies` entry is not a 3-letter uppercase ASCII ISO code."]
    #[error(
        "report plugin currency {0} must be a 3-letter uppercase ASCII currency code such as USD"
    )]
    Currency(String),
    #[doc = r" A currency code appears twice."]
    #[error("report plugin currency {0} appears twice")]
    DuplicateCurrency(String),
    #[doc = r" The `default_time_zone` is not `UTC`, a fixed offset or an IANA zone."]
    #[error("report plugin default_time_zone {zone} is invalid")]
    DefaultTimeZone {
        #[doc = r" The rejected zone string."]
        zone: String,
        #[doc = r" The parse error."]
        #[source]
        source: clams_ledger::ZoneError,
    },
    #[doc = r" The `component_url` field is not a valid `.wasm` URL."]
    #[error(
        "plugin manifest component_url {0} must be an https:// (or loopback http://) URL of at most {MAX_COMPONENT_URL_BYTES} bytes ending in NAME.wasm, with no query, fragment or user"
    )]
    ComponentUrl(String),
}
