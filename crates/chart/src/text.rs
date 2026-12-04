#![doc = r" Validated semantic keys and display labels."]

use std::fmt;
use std::str::FromStr;

use crate::{DisplayLabelError, SemanticKeyError};

#[doc = r" Maximum number of bytes in a semantic account key."]
pub const MAX_SEMANTIC_KEY_BYTES: usize = 128;

#[doc = r" Maximum number of Unicode scalar values in a display label."]
pub const MAX_DISPLAY_LABEL_CHARS: usize = 128;

#[doc = r" A validated, stable machine-readable account key."]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct SemanticKey(String);

impl SemanticKey {
    pub(crate) fn for_standard(account: crate::StandardAccount) -> Self {
        Self(account.key().to_owned())
    }

    #[doc = r" Validates and stores a semantic account key."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`SemanticKeyError`] if the value is empty, untrimmed, longer"]
    #[doc = r" than [`MAX_SEMANTIC_KEY_BYTES`], or does not match the documented key"]
    #[doc = r" grammar."]
    pub fn new(value: &str) -> Result<Self, SemanticKeyError> {
        if value.is_empty() {
            return Err(SemanticKeyError::Empty);
        }
        if value.trim() != value {
            return Err(SemanticKeyError::Untrimmed);
        }
        let length = value.len();
        if length > MAX_SEMANTIC_KEY_BYTES {
            return Err(SemanticKeyError::TooLong {
                length,
                max: MAX_SEMANTIC_KEY_BYTES,
            });
        }
        if !is_valid_semantic_key(value.as_bytes()) {
            return Err(SemanticKeyError::InvalidFormat);
        }
        Ok(Self(value.to_owned()))
    }

    #[doc = r" Returns the key text."]
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for SemanticKey {
    type Err = SemanticKeyError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::new(value)
    }
}

impl fmt::Display for SemanticKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

#[cfg(feature = "serde")]
fn deserialize_text<'de, D, T, E>(deserializer: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: FromStr<Err = E>,
    E: fmt::Display,
{
    let text = <String as serde::Deserialize>::deserialize(deserializer)?;
    text.parse().map_err(serde::de::Error::custom)
}

#[cfg(feature = "serde")]
impl<'de> serde::Deserialize<'de> for SemanticKey {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserialize_text(deserializer)
    }
}

pub(crate) const fn is_valid_semantic_key(bytes: &[u8]) -> bool {
    let Some((first, mut remaining)) = bytes.split_first() else {
        return false;
    };
    if *first < b'a' || *first > b'z' {
        return false;
    }

    let mut previous_was_separator = false;
    while let Some((byte, tail)) = remaining.split_first() {
        let byte = *byte;
        if (byte >= b'a' && byte <= b'z') || (byte >= b'0' && byte <= b'9') {
            previous_was_separator = false;
        } else if matches!(byte, b'.' | b'-' | b'_') && !previous_was_separator {
            previous_was_separator = true;
        } else {
            return false;
        }
        remaining = tail;
    }
    !previous_was_separator
}

#[doc = r" A validated human-readable Unicode account label."]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct DisplayLabel(String);

impl DisplayLabel {
    pub(crate) fn for_standard(account: crate::StandardAccount) -> Self {
        Self(account.label().to_owned())
    }

    #[doc = r" Validates and stores a human-readable account label."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`DisplayLabelError`] if the value is empty, untrimmed, contains"]
    #[doc = r" a control character, or exceeds [`MAX_DISPLAY_LABEL_CHARS`]."]
    pub fn new(value: &str) -> Result<Self, DisplayLabelError> {
        if value.trim().is_empty() {
            return Err(DisplayLabelError::Empty);
        }
        if value.trim() != value {
            return Err(DisplayLabelError::Untrimmed);
        }
        if value.chars().any(char::is_control) {
            return Err(DisplayLabelError::ControlCharacter);
        }
        let length = value.chars().count();
        if length > MAX_DISPLAY_LABEL_CHARS {
            return Err(DisplayLabelError::TooLong {
                length,
                max: MAX_DISPLAY_LABEL_CHARS,
            });
        }
        Ok(Self(value.to_owned()))
    }

    #[doc = r" Returns the display text."]
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for DisplayLabel {
    type Err = DisplayLabelError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::new(value)
    }
}

impl fmt::Display for DisplayLabel {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

#[cfg(feature = "serde")]
impl<'de> serde::Deserialize<'de> for DisplayLabel {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserialize_text(deserializer)
    }
}

