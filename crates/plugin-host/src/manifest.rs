#![doc = r" The plugin manifest: the plugin's identity, version, WIT world and the HTTPS origins the user approves at install."]

use std::fmt;
use std::str::FromStr;

use clams_journal::plugin::PluginId;
use serde::Deserialize;
use url::Url;

#[doc = r" The only WIT world this host runs."]
pub const CONNECTOR_WORLD: &str = "clams:connector/connector-plugin@1.0.0";
#[doc = r" Maximum bytes of a manifest file."]
pub const MAX_MANIFEST_BYTES: usize = 16 * 1024;
#[doc = r" Maximum bytes of a manifest's publisher key."]
pub const MAX_PUBLISHER_BYTES: usize = 128;
#[doc = r" Maximum approved origins in one manifest."]
pub const MAX_ORIGINS: usize = 16;

#[doc = r" Why a manifest was rejected."]
#[derive(Debug, thiserror::Error)]
pub enum ManifestError {
    #[doc = r" The manifest is larger than [`MAX_MANIFEST_BYTES`]."]
    #[error("a plugin manifest must be at most {MAX_MANIFEST_BYTES} bytes")]
    TooLarge,
    #[doc = r" The manifest is not TOML with the fields `id`, `version`, `world` and `origins` and an"]
    #[doc = r" optional `publisher`, and no others."]
    #[error(
        "a plugin manifest must be TOML with the fields id, version, world and origins, an optional publisher, and no others"
    )]
    Syntax(#[source] toml::de::Error),
    #[doc = r" The plugin identifier is invalid."]
    #[error("the plugin manifest id is invalid")]
    Id(#[source] clams_journal::plugin::PluginIdError),
    #[doc = r" The version is not `MAJOR.MINOR.PATCH`."]
    #[error("the plugin manifest version must be MAJOR.MINOR.PATCH in decimal digits")]
    Version,
    #[doc = r" The manifest names a world this host does not run."]
    #[error("the plugin targets world {0}; this host runs only {CONNECTOR_WORLD}")]
    World(String),
    #[doc = r" The origin list is empty or longer than [`MAX_ORIGINS`]."]
    #[error("a plugin manifest must approve 1 to {MAX_ORIGINS} origins")]
    OriginCount,
    #[doc = r" An origin is not a bare `https://host[:port]`."]
    #[error("plugin origin {0} must be a bare https://host[:port] with no path, query or user")]
    Origin(String),
    #[doc = r" The publisher key is empty, too long or not printable text."]
    #[error(
        "the plugin manifest publisher must be the publisher's minisign public key: 1 to {MAX_PUBLISHER_BYTES} bytes of printable ASCII"
    )]
    Publisher,
    #[doc = r" An origin appears twice."]
    #[error("plugin origin {0} appears twice")]
    DuplicateOrigin(String),
}

#[doc = r" A plugin release version, `MAJOR.MINOR.PATCH`."]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PluginVersion {
    major: u32,
    minor: u32,
    patch: u32,
}

impl FromStr for PluginVersion {
    type Err = ManifestError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let mut parts = value.split('.').map(|part| {
            if part.is_empty() || !part.bytes().all(|byte| byte.is_ascii_digit()) {
                return Err(ManifestError::Version);
            }
            part.parse::<u32>().or(Err(ManifestError::Version))
        });
        let (Some(major), Some(minor), Some(patch), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Err(ManifestError::Version);
        };
        Ok(Self {
            major: major?,
            minor: minor?,
            patch: patch?,
        })
    }
}

impl fmt::Display for PluginVersion {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

#[doc = r" An approved HTTPS origin, `https://host[:port]`."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Origin(Url);

impl fmt::Display for Origin {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0.origin().ascii_serialization())
    }
}

impl Origin {
    pub(crate) fn admits(&self, url: &Url) -> bool {
        url.origin() == self.0.origin()
    }
}

impl FromStr for Origin {
    type Err = ManifestError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let rejected = || ManifestError::Origin(value.to_owned());
        let url = Url::parse(value).or(Err(rejected()))?;
        let bare = url.scheme() == "https"
            && url.host().is_some()
            && url.username().is_empty()
            && url.password().is_none()
            && url.path() == "/"
            && url.query().is_none()
            && url.fragment().is_none();
        if bare { Ok(Self(url)) } else { Err(rejected()) }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawManifest {
    id: String,
    version: String,
    world: String,
    origins: Vec<String>,
    publisher: Option<String>,
}

#[doc = r" A validated plugin manifest."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    id: PluginId,
    version: PluginVersion,
    origins: Vec<Origin>,
    publisher: Option<String>,
}

impl Manifest {
    #[doc = r" Parses a TOML manifest with exactly the keys `id` (a plugin id), `version`"]
    #[doc = r" (`MAJOR.MINOR.PATCH`), `world` ([`CONNECTOR_WORLD`]) and `origins` (1 to"]
    #[doc = r" [`MAX_ORIGINS`] bare `https://host[:port]` origins), and optionally `publisher`, the"]
    #[doc = r" publisher's minisign public key that signs the component and manifest."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`ManifestError`] for an oversized or malformed manifest, an invalid id or"]
    #[doc = r" version, another world, or an origin list that is empty, too long, repeated or not"]
    #[doc = r" made of bare HTTPS origins."]
    pub fn parse(text: &str) -> Result<Self, ManifestError> {
        if text.len() > MAX_MANIFEST_BYTES {
            return Err(ManifestError::TooLarge);
        }
        let fields: RawManifest = toml::from_str(text).map_err(ManifestError::Syntax)?;
        if fields.world != CONNECTOR_WORLD {
            return Err(ManifestError::World(fields.world));
        }
        if fields.origins.is_empty() || fields.origins.len() > MAX_ORIGINS {
            return Err(ManifestError::OriginCount);
        }
        let mut origins: Vec<Origin> = Vec::with_capacity(fields.origins.len());
        for text in &fields.origins {
            let origin = text.parse::<Origin>()?;
            if origins.contains(&origin) {
                return Err(ManifestError::DuplicateOrigin(origin.to_string()));
            }
            origins.push(origin);
        }
        if fields.publisher.as_ref().is_some_and(|publisher| {
            publisher.is_empty()
                || publisher.len() > MAX_PUBLISHER_BYTES
                || !publisher.bytes().all(|byte| byte.is_ascii_graphic())
        }) {
            return Err(ManifestError::Publisher);
        }
        Ok(Self {
            id: fields.id.parse().map_err(ManifestError::Id)?,
            version: fields.version.parse()?,
            origins,
            publisher: fields.publisher,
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

    #[doc = r" The publisher's minisign public key, as written; `None` for an unsigned plugin."]
    #[must_use]
    pub fn publisher(&self) -> Option<&str> {
        self.publisher.as_deref()
    }

    #[doc = r" The origins the plugin may fetch from, in manifest order."]
    #[must_use]
    pub fn origins(&self) -> &[Origin] {
        &self.origins
    }
}
