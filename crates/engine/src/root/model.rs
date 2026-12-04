#![doc = "Root model types: the persistence engine kind recorded by a manifest."]

use super::{Deserialize, Error, PathBuf, Serialize, Uuid, fmt, io};

#[doc = r" A physical persistence engine supported by a local root."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EngineKind {
    #[doc = r" `SQLite` adapter."]
    Sqlite,
}

impl EngineKind {
    #[doc = r" Returns the stable manifest spelling of the engine."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Sqlite => "sqlite",
        }
    }
}

impl fmt::Display for EngineKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[doc = r" Access requested when opening an existing root."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RootMode {
    #[doc = r" Normal application access, compatible with other readers and writers."]
    Shared,
    #[doc = r" Offline maintenance access, excluding every open engine handle."]
    Exclusive,
}

#[doc = r" Durable selector for one verified physical backend generation."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RootManifest {
    pub(super) format_version: u32,
    pub(super) root_id: Uuid,
    pub(super) engine: EngineKind,
    pub(super) backend_generation: u64,
    pub(super) backend_directory: String,
}

impl RootManifest {
    #[doc = r" Returns the version of this durable root selector format."]
    #[must_use]
    pub const fn format_version(&self) -> u32 {
        self.format_version
    }

    #[doc = r" Returns the stable root identity used to bind cursors and snapshots."]
    #[must_use]
    pub const fn root_id(&self) -> Uuid {
        self.root_id
    }

    #[doc = r" Returns the selected physical engine."]
    #[must_use]
    pub const fn engine(&self) -> EngineKind {
        self.engine
    }

    #[doc = r" Returns the monotonically increasing backend generation."]
    #[must_use]
    pub const fn backend_generation(&self) -> u64 {
        self.backend_generation
    }

    #[doc = r" Returns the relative directory containing the selected backend."]
    #[must_use]
    pub fn backend_directory(&self) -> &str {
        &self.backend_directory
    }
}

#[doc = r" Root creation, inspection, lease, or manifest failure."]
#[non_exhaustive]
#[derive(Debug, Error)]
pub enum RootError {
    #[doc = r" The supplied root does not exist or is not a directory."]
    #[error("root directory does not exist: {0}")]
    Missing(PathBuf),
    #[doc = r" Creation was requested for an initialized root."]
    #[error("root is already initialized: {0}")]
    AlreadyExists(PathBuf),
    #[doc = r" Another process holds an incompatible lease."]
    #[error("root is busy: {0}")]
    Busy(PathBuf),
    #[doc = r" The root manifest is absent."]
    #[error("root manifest is missing: {0}")]
    MissingManifest(PathBuf),
    #[doc = r" The manifest uses a version this library cannot safely open."]
    #[error("unsupported root manifest version {found}; expected {expected}")]
    UnsupportedManifestVersion {
        #[doc = r" Version found on disk."]
        found: u32,
        #[doc = r" Version understood by this library."]
        expected: u32,
    },
    #[doc = r" The selected physical backend directory is missing."]
    #[error("selected backend directory is missing: {0}")]
    MissingBackend(PathBuf),
    #[doc = r" Manifest-less creation found a nonempty or unsafe backend candidate."]
    #[error("refusing to initialize nonempty manifest-less backend: {0}")]
    UnsafeIncompleteBackend(PathBuf),
    #[doc = r" An untrusted backend directory was absolute or escaped the root."]
    #[error("invalid backend directory in root manifest: {0}")]
    InvalidBackendDirectory(String),
    #[doc = r" The manifest could not be decoded."]
    #[error("invalid root manifest at {path}: {reason}")]
    Manifest {
        #[doc = r" Manifest path."]
        path: PathBuf,
        #[doc = r" TOML decoding failure."]
        reason: String,
    },
    #[doc = r" A selector exceeded the bounded control-file size."]
    #[error("root manifest at {path} is {actual} bytes; maximum is {maximum}")]
    ManifestTooLarge {
        #[doc = r" Manifest path."]
        path: PathBuf,
        #[doc = r" Maximum accepted bytes."]
        maximum: u64,
        #[doc = r" Actual bytes observed, capped at maximum plus one while streaming."]
        actual: u64,
    },
    #[doc = r" A filesystem operation failed."]
    #[error("failed to {action} at {path}: {source}")]
    Io {
        #[doc = r" Operation being attempted."]
        action: &'static str,
        #[doc = r" Relevant path."]
        path: PathBuf,
        #[doc = r" Underlying filesystem failure."]
        #[source]
        source: io::Error,
    },
    #[doc = r" Initial selector rename succeeded, but its directory sync could not be confirmed."]
    #[error("initial root manifest publication is uncertain at {path}: {sync_error}")]
    ManifestPublicationUncertain {
        #[doc = r" Stable root containing the new selector and backend directory."]
        path: PathBuf,
        #[doc = r" Failure while synchronizing the renamed selector."]
        sync_error: io::Error,
    },
    #[doc = r" The manifest could not be encoded."]
    #[error("failed to encode root manifest: {0}")]
    Encode(String),
}
