#![doc = r" The plugin manifest: the plugin's identity, version and WIT world, and what that kind of plugin is allowed: approved HTTPS origins for a connector, report requirements for a report plugin."]

mod error;
mod license;
mod options;
mod origin;
mod report;
mod version;
mod world;

use clams_journal::plugin::PluginId;
use serde::Deserialize;

pub use error::ManifestError;
pub use license::{LicenseRequirement, LicenseScope, LicenseServer};
pub use options::{
    Declared, MAX_OPTION_DESCRIPTION_BYTES, MAX_OPTION_ITEMS, MAX_OPTION_NAME_BYTES,
    MAX_OPTION_TEXT_BYTES, MAX_OPTIONS, OptionDeclaration, OptionDeclarationError, OptionError,
    OptionKind, OptionValue, PluginOption,
};
pub use origin::Origin;
pub use report::{MAX_LOT_METHODS, ReportRequirements};
pub use version::PluginVersion;
pub use world::{PluginKind, World};

#[doc = r" The connector world this host runs, as a connector manifest names it."]
pub const CONNECTOR_WORLD: &str = "clams:connector/connector-plugin@1.0.0";
#[doc = r" The report world this host runs, as a report manifest names it."]
pub const REPORT_WORLD: &str = "clams:report/report-plugin@1.0.0";
#[doc = r" Maximum bytes of a manifest file."]
pub const MAX_MANIFEST_BYTES: usize = 16 * 1024;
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
    publisher: Option<String>,
    origins: Option<Vec<String>>,
    lot_methods: Option<Vec<String>>,
    selection_scopes: Option<Vec<String>>,
    loss_deferral: Option<bool>,
    holding_period: Option<report::RawHoldingPeriod>,
    tax_year_start: Option<String>,
    options: Option<Vec<options::RawOption>>,
    license: Option<license::RawLicense>,
}

#[doc = r" What a plugin of its kind may do, as its manifest grants."]
#[derive(Clone, Debug, PartialEq, Eq)]
enum Grant {
    Connector(Vec<Origin>),
    Report(ReportRequirements),
}

#[doc = r" A validated plugin manifest."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    id: PluginId,
    version: PluginVersion,
    world: World,
    interface_version: PluginVersion,
    publisher: Option<String>,
    license: Option<LicenseRequirement>,
    grant: Grant,
}

fn origins(texts: Option<Vec<String>>) -> Result<Vec<Origin>, ManifestError> {
    let texts = texts.unwrap_or_default();
    if texts.is_empty() || texts.len() > MAX_ORIGINS {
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

fn grant(world: World, fields: RawManifest) -> Result<Grant, ManifestError> {
    match world.kind() {
        PluginKind::Connector => {
            let report_key = [
                ("lot_methods", fields.lot_methods.is_some()),
                ("selection_scopes", fields.selection_scopes.is_some()),
                ("loss_deferral", fields.loss_deferral.is_some()),
                ("holding_period", fields.holding_period.is_some()),
                ("tax_year_start", fields.tax_year_start.is_some()),
                ("options", fields.options.is_some()),
            ]
            .into_iter()
            .find_map(|(key, present)| present.then_some(key));
            if let Some(key) = report_key {
                return Err(ManifestError::ConnectorReportKey(key));
            }
            origins(fields.origins).map(Grant::Connector)
        }
        PluginKind::Report => {
            if fields.origins.is_some() {
                return Err(ManifestError::ReportOrigins);
            }
            ReportRequirements::parse(
                &fields.id,
                report::RawReportKeys {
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
    }
}

impl Manifest {
    #[doc = r" Parses a TOML manifest. Every manifest has `id` (a plugin id), `version`"]
    #[doc = r" (`MAJOR.MINOR.PATCH`), `world` (a world and interface version this host runs, such as"]
    #[doc = r" [`CONNECTOR_WORLD`] or [`REPORT_WORLD`]) and optionally `publisher`, the publisher's"]
    #[doc = r" minisign public key, and a `[license]` table with `server`, the license server's bare"]
    #[doc = r" origin, and `scope`, `tax-year` (report plugins only) or `period`. A connector adds"]
    #[doc = r" `origins`, 1 to [`MAX_ORIGINS`] bare `https://host[:port]` origins. A report plugin names"]
    #[doc = r" no origins and adds `lot_methods`, optionally `selection_scopes`, `loss_deferral`, a"]
    #[doc = r" `[holding_period]` table, `tax_year_start` and `[[options]]`."]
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
        let id = fields.id.parse().map_err(ManifestError::Id)?;
        let version = fields.version.parse()?;
        let publisher = fields.publisher.take();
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
            publisher,
            license,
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

    #[doc = r" The origins the plugin may fetch from, in manifest order; none for a report plugin."]
    #[must_use]
    pub fn origins(&self) -> &[Origin] {
        match &self.grant {
            Grant::Connector(origins) => origins,
            Grant::Report(_) => &[],
        }
    }

    #[doc = r" A report plugin's requirements; `None` for a connector."]
    #[must_use]
    pub const fn report(&self) -> Option<&ReportRequirements> {
        match &self.grant {
            Grant::Report(requirements) => Some(requirements),
            Grant::Connector(_) => None,
        }
    }
}
