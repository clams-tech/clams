#![doc = "Schema version for declarative CSV and JSON statement mappings."]

use crate::custom::CustomMappingError;
use crate::native_json;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};
use std::fmt;
use std::str::FromStr;

#[doc = "Schema version declared by a mapping document, spelled `MAJOR.MINOR`."]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MappingVersion {
    #[doc = "Breaking schema major version."]
    pub major: u32,
    #[doc = "Additive schema minor version."]
    pub minor: u32,
}

impl MappingVersion {
    #[doc = "Initial mapping schema version, used when a document omits `version`."]
    pub const V1_0: Self = Self { major: 1, minor: 0 };

    #[doc = "Newest mapping schema version supported by this release."]
    pub const CURRENT: Self = Self::V1_0;

    #[doc = "Human-readable range of supported schema versions."]
    pub const SUPPORTED_LABEL: &str = "1.0";

    #[doc = "Returns whether this is the implicit default version omitted on serialization."]
    #[must_use]
    pub const fn is_default(&self) -> bool {
        self.major == Self::V1_0.major && self.minor == Self::V1_0.minor
    }

    #[doc = "Checks that this mapping version is supported by the current decoder."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns [`CustomMappingError::UnsupportedVersion`] for an unsupported major or newer minor version."]
    pub fn check_supported(self) -> Result<(), CustomMappingError> {
        if (Self::V1_0..=Self::CURRENT).contains(&self) {
            return Ok(());
        }
        Err(CustomMappingError::UnsupportedVersion {
            found: self.to_string(),
            supported: Self::SUPPORTED_LABEL,
        })
    }
}

impl Default for MappingVersion {
    fn default() -> Self {
        Self::V1_0
    }
}

impl fmt::Display for MappingVersion {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}.{}", self.major, self.minor)
    }
}

impl FromStr for MappingVersion {
    type Err = CustomMappingError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let Some((major, minor)) = text.split_once('.') else {
            return Err(CustomMappingError::Invalid(
                "mapping version must be MAJOR.MINOR",
            ));
        };
        Ok(Self {
            major: parse_part(major)?,
            minor: parse_part(minor)?,
        })
    }
}

fn parse_part(text: &str) -> Result<u32, CustomMappingError> {
    let invalid = || CustomMappingError::Invalid("mapping version must be MAJOR.MINOR");
    let raw = native_json::parse_canonical_u64(text).ok_or_else(invalid)?;
    match u32::try_from(raw) {
        Ok(value) => Ok(value),
        Err(error) => {
            let _: std::num::TryFromIntError = error;
            Err(invalid())
        }
    }
}

impl Serialize for MappingVersion {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for MappingVersion {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        text.parse::<Self>().map_err(serde::de::Error::custom)
    }
}

pub(super) fn check_json_version(fields: &Map<String, Value>) -> Result<(), CustomMappingError> {
    let Some(raw) = fields.get("version") else {
        return Ok(());
    };
    let Some(text) = raw.as_str() else {
        return Err(CustomMappingError::Invalid(
            "mapping version must be a MAJOR.MINOR string",
        ));
    };
    text.parse::<MappingVersion>()?.check_supported()
}
