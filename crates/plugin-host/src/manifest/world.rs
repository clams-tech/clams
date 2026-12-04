#![doc = r" The plugin worlds and interface versions this host runs, and the versioning policy that admits a manifest's world."]
#![doc = r""]
#![doc = r" Every interface is semver-versioned. A minor version only adds: host functions older plugins"]
#![doc = r" never call, and optional exports the host probes for. A breaking change is a new major,"]
#![doc = r" which the host runs beside the previous one by translating it to the current internal types."]
#![doc = r" The host supports the current and the previous major of each interface. Adding a major is a"]
#![doc = r" new [`World`] variant, its row in [`SUPPORTED`] and its arm in each exhaustive `match`."]

use std::fmt;

use super::{ManifestError, PluginVersion};

#[doc = r" What a plugin does for the book."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PluginKind {
    #[doc = r" Syncs one provider's accounts into the book over approved HTTPS origins."]
    Connector,
    #[doc = r" Renders a tax-year report from host-supplied gains; it can contact nothing."]
    Report,
    #[doc = "Maps a local CSV statement through the Custom importer without running code."]
    CsvTemplate,
}

impl PluginKind {
    #[doc = r" The stable lowercase name printed by plugin commands."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Connector => "connector",
            Self::Report => "report",
            Self::CsvTemplate => "csv-template",
        }
    }
}

impl fmt::Display for PluginKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[doc = r" A world major this host runs."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum World {
    #[doc = r" `clams:connector/connector-plugin@1.x`."]
    ConnectorV1,
    #[doc = r" `clams:report/report-plugin@1.x`."]
    ReportV1,
    #[doc = r" `clams:report/streaming-report-plugin@1.x`."]
    StreamingReportV1,
    #[doc = "Data-only `clams:csv-template/csv-template@1.x`."]
    CsvTemplateV1,
}

#[doc = r" One supported world major and the newest minor of it this host provides."]
struct Supported {
    world: World,
    package: &'static str,
    name: &'static str,
    major: u32,
    minor: u32,
}

#[doc = r" Every world major this host runs: the current and previous major of each interface."]
const SUPPORTED: [Supported; 4] = [
    Supported {
        world: World::ConnectorV1,
        package: "clams:connector",
        name: "connector-plugin",
        major: 1,
        minor: 1,
    },
    Supported {
        world: World::ReportV1,
        package: "clams:report",
        name: "report-plugin",
        major: 1,
        minor: 1,
    },
    Supported {
        world: World::StreamingReportV1,
        package: "clams:report",
        name: "streaming-report-plugin",
        major: 1,
        minor: 1,
    },
    Supported {
        world: World::CsvTemplateV1,
        package: "clams:csv-template",
        name: "csv-template",
        major: 1,
        minor: 0,
    },
];

impl World {
    #[doc = r" What plugins of this world do."]
    #[must_use]
    pub const fn kind(self) -> PluginKind {
        match self {
            Self::ConnectorV1 => PluginKind::Connector,
            Self::ReportV1 | Self::StreamingReportV1 => PluginKind::Report,
            Self::CsvTemplateV1 => PluginKind::CsvTemplate,
        }
    }

    #[doc = r" The interface package, such as `clams:report`."]
    #[must_use]
    pub const fn package(self) -> &'static str {
        match self {
            Self::ConnectorV1 => "clams:connector",
            Self::ReportV1 | Self::StreamingReportV1 => "clams:report",
            Self::CsvTemplateV1 => "clams:csv-template",
        }
    }

    #[doc = r" Reads a manifest's `world`, `PACKAGE/WORLD@MAJOR.MINOR.PATCH`, into the world major and"]
    #[doc = r" the exact interface version it names."]
    pub(crate) fn parse(text: &str) -> Result<(Self, PluginVersion), ManifestError> {
        let unknown = || ManifestError::World(text.to_owned());
        let (path, version) = text.split_once('@').ok_or_else(unknown)?;
        let (package, name) = path.split_once('/').ok_or_else(unknown)?;
        let version: PluginVersion = version.parse().or(Err(unknown()))?;
        let mut known = SUPPORTED
            .iter()
            .filter(|supported| supported.package == package && supported.name == name)
            .peekable();
        if known.peek().is_none() {
            return Err(unknown());
        }
        let mut offered = Vec::new();
        for supported in known {
            if supported.major == version.major() && version.minor() <= supported.minor {
                return Ok((supported.world, version));
            }
            offered.push(format!(
                "{package}/{name}@{}.{}",
                supported.major, supported.minor
            ));
        }
        Err(ManifestError::UnsupportedWorld {
            world: text.to_owned(),
            supported: offered.join(" and "),
        })
    }
}

#[doc = r" Every world this host runs, as `PACKAGE/WORLD@MAJOR.MINOR`, for messages."]
pub(super) fn supported_worlds() -> String {
    SUPPORTED
        .iter()
        .map(|supported| {
            format!(
                "{}/{}@{}.{}",
                supported.package, supported.name, supported.major, supported.minor
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}
