#![doc = r" The plugin manifest: the plugin's identity, version and WIT world, and what that kind of plugin is allowed: approved HTTPS origins for a connector, report requirements for a report plugin."]

mod error;
mod license;
mod metadata;
mod options;
mod origin;
mod report;
mod version;
mod world;

use clams_journal::plugin::PluginId;
use serde::Deserialize;

pub use error::ManifestError;
pub use license::{LicenseRequirement, LicenseScope, LicenseServer};
pub(crate) use options::resolve as resolve_options;
pub use options::{
    Declared, MAX_CHOICE_BYTES, MAX_OPTION_CHOICES, MAX_OPTION_DESCRIPTION_BYTES, MAX_OPTION_ITEMS,
    MAX_OPTION_NAME_BYTES, MAX_OPTION_TEXT_BYTES, MAX_OPTIONS, OptionDeclaration,
    OptionDeclarationError, OptionError, OptionKind, OptionValue, PluginOption,
};
pub use origin::Origin;
pub use report::{MAX_CURRENCIES, MAX_LOT_METHODS, ReportDataset, ReportRequirements};
pub use version::PluginVersion;
pub use world::{PluginKind, World};

#[doc = r" The connector world this host runs, as a connector manifest names it."]
pub const CONNECTOR_WORLD: &str = "clams:connector/connector-plugin@1.0.0";
#[doc = r" The report world this host runs, as a report manifest names it."]
pub const REPORT_WORLD: &str = "clams:report/report-plugin@1.0.0";
#[doc = r" Maximum bytes of a manifest file."]
pub const MAX_MANIFEST_BYTES: usize = 64 * 1024;
#[doc = r" Maximum bytes of a manifest's publisher key."]
pub const MAX_PUBLISHER_BYTES: usize = 128;
#[doc = r" Maximum approved origins in one manifest."]
pub const MAX_ORIGINS: usize = 16;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawManifest {
    id: String,
    version: String,
    world: String,
    name: Option<String>,
    description: Option<String>,
    author: Option<String>,
    homepage: Option<String>,
    credential_help: Option<String>,
    component_sha256: Option<String>,
    component_url: Option<String>,
    publisher: Option<String>,
    origins: Option<Vec<String>>,
    credential_file: Option<bool>,
    user_endpoint: Option<bool>,
    inputs: Option<Vec<String>>,
    currencies: Option<Vec<String>>,
    default_time_zone: Option<String>,
    lot_methods: Option<Vec<String>>,
    selection_scopes: Option<Vec<String>>,
    loss_deferral: Option<bool>,
    holding_period: Option<report::RawHoldingPeriod>,
    tax_year_start: Option<String>,
    options: Option<Vec<options::RawOption>>,
    license: Option<license::RawLicense>,
    mapping: Option<String>,
}

#[doc = r" What a plugin of its kind may do, as its manifest grants."]
#[derive(Clone, Debug, PartialEq, Eq)]
enum Grant {
    Connector {
        origins: Vec<Origin>,
        options: Vec<OptionDeclaration>,
        user_endpoint: bool,
    },
    Report(ReportRequirements),
    CsvTemplate(String),
}

#[doc = r" A validated plugin manifest."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    id: PluginId,
    version: PluginVersion,
    world: World,
    interface_version: PluginVersion,
    metadata: metadata::ManifestMetadata,
    publisher: Option<String>,
    license: Option<LicenseRequirement>,
    credential_file: bool,
    grant: Grant,
}

fn origins(texts: Option<Vec<String>>, allow_empty: bool) -> Result<Vec<Origin>, ManifestError> {
    let texts = texts.unwrap_or_default();
    if (!allow_empty && texts.is_empty()) || texts.len() > MAX_ORIGINS {
        return Err(ManifestError::OriginCount);
    }
    let mut origins: Vec<Origin> = Vec::with_capacity(texts.len());
    for text in &texts {
        let origin = text.parse::<Origin>()?;
        if origins.contains(&origin) {
            return Err(ManifestError::DuplicateOrigin(origin.to_string()));
        }
        origins.push(origin);
    }
    Ok(origins)
}

impl RawManifest {
    fn report_only_key(&self) -> Option<&'static str> {
        [
            ("inputs", self.inputs.is_some()),
            ("currencies", self.currencies.is_some()),
            ("default_time_zone", self.default_time_zone.is_some()),
            ("lot_methods", self.lot_methods.is_some()),
            ("selection_scopes", self.selection_scopes.is_some()),
            ("loss_deferral", self.loss_deferral.is_some()),
            ("holding_period", self.holding_period.is_some()),
            ("tax_year_start", self.tax_year_start.is_some()),
        ]
        .into_iter()
        .find_map(|(key, present)| present.then_some(key))
    }

    fn csv_template(self) -> Result<Grant, ManifestError> {
        if let Some(key) = self.report_only_key() {
            return Err(ManifestError::CsvTemplateKey(key));
        }
        if self.options.is_some() {
            return Err(ManifestError::CsvTemplateKey("options"));
        }
        if self.origins.is_some() {
            return Err(ManifestError::CsvTemplateKey("origins"));
        }
        self.mapping
            .map(Grant::CsvTemplate)
            .ok_or(ManifestError::MissingMapping)
    }
}

fn grant(world: World, fields: RawManifest) -> Result<Grant, ManifestError> {
    if fields.mapping.is_some() && world.kind() != PluginKind::CsvTemplate {
        return Err(ManifestError::MappingKind);
    }
    match world.kind() {
        PluginKind::Connector => {
            if let Some(key) = fields.report_only_key() {
                return Err(ManifestError::ConnectorReportKey(key));
            }
            let user_endpoint = fields.user_endpoint.unwrap_or_default();
            let parsed_origins = origins(fields.origins, user_endpoint)?;
            let parsed_options =
                options::declarations(fields.options).map_err(ManifestError::Options)?;
            Ok(Grant::Connector {
                origins: parsed_origins,
                options: parsed_options,
                user_endpoint,
            })
        }
        PluginKind::Report => {
            if fields.origins.is_some() {
                return Err(ManifestError::ReportOrigins);
            }
            ReportRequirements::parse(
                &fields.id,
                report::RawReportKeys {
                    inputs: fields.inputs,
                    currencies: fields.currencies,
                    default_time_zone: fields.default_time_zone,
                    lot_methods: fields.lot_methods,
                    selection_scopes: fields.selection_scopes,
                    loss_deferral: fields.loss_deferral,
                    holding_period: fields.holding_period,
                    tax_year_start: fields.tax_year_start,
                    options: fields.options,
                },
            )
            .map(Grant::Report)
        }
        PluginKind::CsvTemplate => fields.csv_template(),
    }
}

impl Manifest {
    #[doc = r" Parses a TOML manifest. Every manifest has `id` (a plugin id), `version`"]
    #[doc = r" (`MAJOR.MINOR.PATCH`), `world` (a world and interface version this host runs, such as"]
    #[doc = r" [`CONNECTOR_WORLD`] or [`REPORT_WORLD`]) and optionally `publisher`, the publisher's"]
    #[doc = r" minisign public key, and a `[license]` table with `server`, the license server's bare"]
    #[doc = r" origin, and `scope`, `tax-year` (report plugins only) or `period`. A connector adds"]
    #[doc = r" `origins`, 1 to [`MAX_ORIGINS`] bare `https://host[:port]` origins, and may set `credential_file = true` for direct credentials. A report plugin names"]
    #[doc = r" no origins and adds `lot_methods`, optionally `selection_scopes`, `loss_deferral`, a"]
    #[doc = r" `[holding_period]` table, `tax_year_start` and `[[options]]`. A CSV template includes"]
    #[doc = r" a Custom CSV mapping in `mapping` and may name a publisher."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`ManifestError`] for an oversized or malformed manifest, an invalid id or"]
    #[doc = r" version, an unknown world or an unsupported interface version, or keys that do not suit"]
    #[doc = r" the plugin's kind or are invalid."]
    pub fn parse(text: &str) -> Result<Self, ManifestError> {
        if text.len() > MAX_MANIFEST_BYTES {
            return Err(ManifestError::TooLarge);
        }
        let mut fields: RawManifest = toml::from_str(text).map_err(ManifestError::Syntax)?;
        let (world, interface_version) = World::parse(&fields.world)?;
        if fields.publisher.as_ref().is_some_and(|publisher| {
            publisher.is_empty()
                || publisher.len() > MAX_PUBLISHER_BYTES
                || !publisher.bytes().all(|byte| byte.is_ascii_graphic())
        }) {
            return Err(ManifestError::Publisher);
        }
        if fields.credential_file.is_some() && world.kind() != PluginKind::Connector {
            return Err(ManifestError::ConnectorCredentialFile);
        }
        if fields.user_endpoint.is_some() && world.kind() != PluginKind::Connector {
            return Err(ManifestError::ConnectorUserEndpoint);
        }
        let id = fields.id.parse().map_err(ManifestError::Id)?;
        let version = fields.version.parse()?;
        let metadata = metadata::parse(
            metadata::RawMetadata {
                name: fields.name.take(),
                description: fields.description.take(),
                author: fields.author.take(),
                homepage: fields.homepage.take(),
                credential_help: fields.credential_help.take(),
                component_sha256: fields.component_sha256.take(),
                component_url: fields.component_url.take(),
            },
            world.kind(),
        )?;
        let publisher = fields.publisher.take();
        if world.kind() == PluginKind::CsvTemplate && fields.license.is_some() {
            return Err(ManifestError::CsvTemplateKey("license"));
        }
        let license = fields
            .license
            .take()
            .map(|raw| LicenseRequirement::parse(raw, world.kind()))
            .transpose()?;
        Ok(Self {
            id,
            version,
            world,
            interface_version,
            metadata,
            publisher,
            license,
            credential_file: fields.credential_file.unwrap_or_default(),
            grant: grant(world, fields)?,
        })
    }

    #[doc = r" The plugin's identifier."]
    #[must_use]
    pub const fn id(&self) -> &PluginId {
        &self.id
    }

    #[doc = r" The plugin's release version."]
    #[must_use]
    pub const fn version(&self) -> PluginVersion {
        self.version
    }

    #[doc = r" The world major the plugin targets."]
    #[must_use]
    pub const fn world(&self) -> World {
        self.world
    }

    #[doc = r" What the plugin does: connector or report."]
    #[must_use]
    pub const fn kind(&self) -> PluginKind {
        self.world.kind()
    }

    #[doc = r" The interface the plugin targets, as `PACKAGE@MAJOR.MINOR.PATCH`, such as"]
    #[doc = r" `clams:report@1.0.0`."]
    #[must_use]
    pub fn interface(&self) -> String {
        format!("{}@{}", self.world.package(), self.interface_version)
    }

    #[doc = r" The plugin's optional human-readable display name."]
    #[must_use]
    pub fn name(&self) -> Option<&str> {
        self.metadata.name.as_deref()
    }

    #[doc = r" The plugin's optional short description."]
    #[must_use]
    pub fn description(&self) -> Option<&str> {
        self.metadata.description.as_deref()
    }

    #[doc = r" The plugin's optional author or publisher display name."]
    #[must_use]
    pub fn author(&self) -> Option<&str> {
        self.metadata.author.as_deref()
    }

    #[doc = r" The plugin's optional HTTPS homepage URL."]
    #[must_use]
    pub fn homepage(&self) -> Option<&str> {
        self.metadata.homepage.as_deref()
    }

    #[doc = r" Optional guidance for obtaining a connector's credential."]
    #[must_use]
    pub fn credential_help(&self) -> Option<&str> {
        self.metadata.credential_help.as_deref()
    }

    #[doc = r" Optional lowercase hex SHA-256 digest of the plugin's WebAssembly component."]
    #[must_use]
    pub fn component_sha256(&self) -> Option<&str> {
        self.metadata.component_sha256.as_deref()
    }

    #[doc = r" Optional explicit `.wasm` download URL for the plugin's WebAssembly component."]
    #[must_use]
    pub fn component_url(&self) -> Option<&str> {
        self.metadata.component_url.as_deref()
    }

    #[doc = r" The publisher's minisign public key, as written; `None` for an unsigned plugin."]
    #[must_use]
    pub fn publisher(&self) -> Option<&str> {
        self.publisher.as_deref()
    }

    #[doc = r" The license the plugin needs before the host calls it; `None` when it needs none."]
    #[must_use]
    pub const fn license(&self) -> Option<&LicenseRequirement> {
        self.license.as_ref()
    }

    #[doc = r" Whether the connector takes an API credential file in place of browser authorization."]
    #[must_use]
    pub const fn credential_file(&self) -> bool {
        self.credential_file
    }

    #[doc = r" Whether the connector accepts a user-configured endpoint URL per connection (for self-hosted nodes or APIs)."]
    #[must_use]
    pub const fn user_endpoint(&self) -> bool {
        match &self.grant {
            Grant::Connector { user_endpoint, .. } => *user_endpoint,
            Grant::Report(_) | Grant::CsvTemplate(_) => false,
        }
    }

    #[doc = r" The per-connection options a connector plugin declares, or empty for other kinds."]
    #[must_use]
    pub fn connector_options(&self) -> &[OptionDeclaration] {
        match &self.grant {
            Grant::Connector { options, .. } => options,
            Grant::Report(_) | Grant::CsvTemplate(_) => &[],
        }
    }

    #[doc = r" The origins the plugin may fetch from, in manifest order; empty for report plugins and CSV templates."]
    #[must_use]
    pub fn origins(&self) -> &[Origin] {
        match &self.grant {
            Grant::Connector { origins, .. } => origins,
            Grant::Report(_) | Grant::CsvTemplate(_) => &[],
        }
    }

    #[doc = "The Custom CSV mapping JSON carried by a data-only template."]
    #[must_use]
    pub fn csv_mapping(&self) -> Option<&str> {
        match &self.grant {
            Grant::CsvTemplate(mapping) => Some(mapping),
            Grant::Connector { .. } | Grant::Report(_) => None,
        }
    }

    #[doc = r" A report plugin's requirements, when present."]
    #[must_use]
    pub const fn report(&self) -> Option<&ReportRequirements> {
        match &self.grant {
            Grant::Report(requirements) => Some(requirements),
            Grant::Connector { .. } | Grant::CsvTemplate(_) => None,
        }
    }
}
