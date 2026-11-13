#![doc = "Checked conversions between transaction positions and the integer widths that serialize them."]
use std::num::TryFromIntError;
use thiserror::Error;

#[doc = r" A transaction index or count did not fit the integer type that addresses it."]
#[derive(Debug, Clone, PartialEq, Eq, Error, serde::Serialize, serde::Deserialize)]
#[error("{what} does not fit its index type: {source}")]
pub struct IndexConversionError {
    what: String,
    #[source]
    #[serde(
        serialize_with = "serialize_error",
        deserialize_with = "deserialize_error"
    )]
    source: TryFromIntError,
}

impl IndexConversionError {
    #[doc = r" Names the index or count that failed to convert."]
    #[must_use]
    pub fn what(&self) -> &str {
        &self.what
    }
}

#[doc = r" Converts a serialized `u32` index into a slice position."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns [`IndexConversionError`] naming `what` when the platform cannot address `index`."]
pub fn slice_position(index: u32, what: &'static str) -> Result<usize, IndexConversionError> {
    usize::try_from(index).map_err(|source| IndexConversionError {
        what: what.to_owned(),
        source,
    })
}

#[doc = r" Converts a slice position into a serialized `u32` index."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns [`IndexConversionError`] naming `what` when `position` exceeds `u32::MAX`."]
pub fn serialized_index(position: usize, what: &'static str) -> Result<u32, IndexConversionError> {
    u32::try_from(position).map_err(|source| IndexConversionError {
        what: what.to_owned(),
        source,
    })
}

fn serialize_error<S: serde::Serializer>(
    value: &impl std::fmt::Display,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(&value.to_string())
}

fn deserialize_error<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<TryFromIntError, D::Error> {
    use serde::{Deserialize as _, de::Error as _};
    let text = String::deserialize(deserializer)?;
    match u8::try_from(u16::MAX) {
        Err(error) if text == error.to_string() => Ok(error),
        _ => Err(D::Error::custom("unsupported integer conversion error")),
    }
}
