#![doc = r" The identifier of the connector plugin a plugin connection syncs through."]

use std::fmt;
use std::str::FromStr;

#[doc = r" Maximum bytes of a plugin identifier."]
pub const MAX_PLUGIN_ID_BYTES: usize = 64;

#[doc = r" A connector plugin's identifier, such as `mercury`: 1 to [`MAX_PLUGIN_ID_BYTES`] bytes of"]
#[doc = r" lowercase ASCII letters, digits and hyphens, starting with a letter."]
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct PluginId(String);

#[doc = r" Text that is not a valid [`PluginId`]."]
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
#[error(
    "a plugin id is 1 to 64 lowercase ASCII letters, digits and hyphens, starting with a letter"
)]
pub struct PluginIdError;

impl PluginId {
    #[doc = r" The identifier text."]
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for PluginId {
    type Err = PluginIdError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let valid = value.len() <= MAX_PLUGIN_ID_BYTES
            && value.starts_with(|first: char| first.is_ascii_lowercase())
            && value
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-');
        if valid {
            Ok(Self(value.to_owned()))
        } else {
            Err(PluginIdError)
        }
    }
}

impl fmt::Display for PluginId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}
