#![doc = "Validated release versions, supported cargo-dist target triples and update selection types."]

use std::fmt;
use std::str::FromStr;

use semver::Version;

use super::UpdateError;

#[doc = "Archive compression and container format used by a prebuilt Clams release."]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ArchiveFormat {
    #[doc = "XZ-compressed tar archive used on macOS and Linux."]
    TarXz,
    #[doc = "ZIP archive used on Windows."]
    Zip,
}

#[doc = "A canonical Clams semantic version without build metadata."]
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ReleaseVersion(Version);

impl ReleaseVersion {
    #[doc = "Parses a release version with an optional leading `v`, rejecting build metadata."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns [`UpdateError::InvalidVersion`] for non-semver input or build metadata."]
    pub fn parse(raw: &str) -> Result<Self, UpdateError> {
        let trimmed = raw.trim();
        let body = trimmed.strip_prefix('v').unwrap_or(trimmed);
        let parsed = Version::parse(body).map_err(|error| UpdateError::InvalidVersion {
            value: format!("{raw} ({error})"),
        })?;
        if !parsed.build.is_empty() || parsed.to_string() != body {
            return Err(UpdateError::InvalidVersion {
                value: raw.to_owned(),
            });
        }
        Ok(Self(parsed))
    }

    #[doc = "Parses a canonical Git release tag of the form `v<major>.<minor>.<patch>[-<pre>]`."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns [`UpdateError::InvalidVersion`] when `tag` does not start with `v` or is not canonical."]
    pub fn from_tag(tag: &str) -> Result<Self, UpdateError> {
        let Some(body) = tag.strip_prefix('v') else {
            return Err(UpdateError::InvalidVersion {
                value: tag.to_owned(),
            });
        };
        let parsed = Self::parse(body)?;
        if parsed.as_tag() != tag {
            return Err(UpdateError::InvalidVersion {
                value: tag.to_owned(),
            });
        }
        Ok(parsed)
    }

    #[doc = "The canonical Git tag for this release, such as `v2.1.0`."]
    #[must_use]
    pub fn as_tag(&self) -> String {
        format!("v{}", self.0)
    }
}

impl FromStr for ReleaseVersion {
    type Err = UpdateError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::parse(text)
    }
}

impl fmt::Display for ReleaseVersion {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, formatter)
    }
}

#[doc = "Prebuilt release target triples published by the Clams release workflow."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReleaseTarget {
    #[doc = "Apple Silicon macOS (`aarch64-apple-darwin`)."]
    Aarch64AppleDarwin,
    #[doc = "Intel macOS (`x86_64-apple-darwin`)."]
    X86_64AppleDarwin,
    #[doc = "ARM64 Linux (`aarch64-unknown-linux-gnu`)."]
    Aarch64UnknownLinuxGnu,
    #[doc = "x86-64 Linux (`x86_64-unknown-linux-gnu`)."]
    X86_64UnknownLinuxGnu,
    #[doc = "x86-64 Windows (`x86_64-pc-windows-msvc`)."]
    X86_64PcWindowsMsvc,
}

impl ReleaseTarget {
    #[doc = "The release target matching the operating system, CPU architecture and ABI of this binary."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns [`UpdateError::UnsupportedPlatform`] when no prebuilt archive is published for this host."]
    pub const fn current() -> Result<Self, UpdateError> {
        let abi = if cfg!(target_env = "gnu") {
            "gnu"
        } else if cfg!(target_env = "musl") {
            "musl"
        } else if cfg!(target_env = "msvc") {
            "msvc"
        } else {
            "default"
        };
        Self::from_os_arch_abi(std::env::consts::OS, std::env::consts::ARCH, abi)
    }

    #[doc = "Resolves the release target for an explicit `(os, arch, abi)` triple."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns [`UpdateError::UnsupportedPlatform`] when no prebuilt archive exists for `(os, arch, abi)`."]
    pub const fn from_os_arch_abi(
        os: &'static str,
        arch: &'static str,
        abi: &'static str,
    ) -> Result<Self, UpdateError> {
        match (os.as_bytes(), arch.as_bytes(), abi.as_bytes()) {
            (b"macos", b"aarch64", _) => Ok(Self::Aarch64AppleDarwin),
            (b"macos", b"x86_64", _) => Ok(Self::X86_64AppleDarwin),
            (b"linux", b"aarch64", b"gnu") => Ok(Self::Aarch64UnknownLinuxGnu),
            (b"linux", b"x86_64", b"gnu") => Ok(Self::X86_64UnknownLinuxGnu),
            (b"windows", b"x86_64", b"msvc") => Ok(Self::X86_64PcWindowsMsvc),
            _ => Err(UpdateError::UnsupportedPlatform { os, arch, abi }),
        }
    }

    #[doc = "The Rust/cargo-dist target triple."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Aarch64AppleDarwin => "aarch64-apple-darwin",
            Self::X86_64AppleDarwin => "x86_64-apple-darwin",
            Self::Aarch64UnknownLinuxGnu => "aarch64-unknown-linux-gnu",
            Self::X86_64UnknownLinuxGnu => "x86_64-unknown-linux-gnu",
            Self::X86_64PcWindowsMsvc => "x86_64-pc-windows-msvc",
        }
    }

    #[doc = "The archive asset file name attached to a Clams GitHub Release."]
    #[must_use]
    pub const fn archive_name(self) -> &'static str {
        match self {
            Self::Aarch64AppleDarwin => "clams-cli-aarch64-apple-darwin.tar.xz",
            Self::X86_64AppleDarwin => "clams-cli-x86_64-apple-darwin.tar.xz",
            Self::Aarch64UnknownLinuxGnu => "clams-cli-aarch64-unknown-linux-gnu.tar.xz",
            Self::X86_64UnknownLinuxGnu => "clams-cli-x86_64-unknown-linux-gnu.tar.xz",
            Self::X86_64PcWindowsMsvc => "clams-cli-x86_64-pc-windows-msvc.zip",
        }
    }

    #[doc = "The executable file name inside the release archive."]
    #[must_use]
    pub const fn binary_name(self) -> &'static str {
        match self {
            Self::X86_64PcWindowsMsvc => "clams.exe",
            Self::Aarch64AppleDarwin
            | Self::X86_64AppleDarwin
            | Self::Aarch64UnknownLinuxGnu
            | Self::X86_64UnknownLinuxGnu => "clams",
        }
    }

    pub(super) const fn archive_format(self) -> ArchiveFormat {
        match self {
            Self::X86_64PcWindowsMsvc => ArchiveFormat::Zip,
            Self::Aarch64AppleDarwin
            | Self::X86_64AppleDarwin
            | Self::Aarch64UnknownLinuxGnu
            | Self::X86_64UnknownLinuxGnu => ArchiveFormat::TarXz,
        }
    }
}

impl fmt::Display for ReleaseTarget {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[doc = "Which release the caller asked to install."]
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateSelection {
    #[doc = "The latest GitHub release; refuses automatic downgrades."]
    Latest,
    #[doc = "A specific release version, permitting explicit downgrades or pinning."]
    Exact(ReleaseVersion),
}

#[doc = "Relationship between the running version and the resolved target release."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateKind {
    #[doc = "The running binary already matches the target release."]
    UpToDate,
    #[doc = "The target release is newer than the running binary."]
    Upgrade,
    #[doc = "The caller explicitly selected a release older than the running binary."]
    Downgrade,
}

impl UpdateKind {
    #[doc = "Whether applying the plan replaces the installed binary."]
    #[must_use]
    pub const fn would_change(self) -> bool {
        match self {
            Self::UpToDate => false,
            Self::Upgrade | Self::Downgrade => true,
        }
    }
}
