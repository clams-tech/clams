#![doc = r" A `MAJOR.MINOR.PATCH` version, for plugin releases and for the interface versions their worlds name."]

use std::fmt;
use std::str::FromStr;

use super::ManifestError;

#[doc = r" A plugin release version, `MAJOR.MINOR.PATCH`."]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PluginVersion {
    major: u32,
    minor: u32,
    patch: u32,
}

impl PluginVersion {
    #[doc = r" The major version."]
    #[must_use]
    pub const fn major(self) -> u32 {
        self.major
    }

    #[doc = r" The minor version."]
    #[must_use]
    pub const fn minor(self) -> u32 {
        self.minor
    }

    #[doc = r" The patch version."]
    #[must_use]
    pub const fn patch(self) -> u32 {
        self.patch
    }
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
