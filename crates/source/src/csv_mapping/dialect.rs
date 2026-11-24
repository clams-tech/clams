#![doc = "Supported delimiter and quote conventions for declarative CSV files."]

use serde::{Deserialize, Serialize};

#[doc = "Maximum leading preamble lines a CSV mapping may skip before the header row."]
pub const MAX_CSV_SKIP_ROWS: usize = 64;

#[doc = "Delimiter, quote and preamble conventions common to all alternatives of one mapping."]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CsvDialect {
    #[doc = "Character that separates cells."]
    pub delimiter: CsvDelimiter,
    #[doc = "Character that encloses an escaped cell, if any."]
    pub quote: CsvQuote,
    #[doc = "Leading non-header lines to skip before reading the CSV header row."]
    #[serde(default, skip_serializing_if = "is_zero")]
    pub skip_rows: usize,
}

fn is_zero(value: &impl PartialEq<usize>) -> bool {
    value.eq(&0)
}

#[doc = "Supported single-byte CSV separators."]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CsvDelimiter {
    #[doc = "Comma separator."]
    #[default]
    Comma,
    #[doc = "Semicolon separator."]
    Semicolon,
    #[doc = "Horizontal tab separator."]
    Tab,
}

impl CsvDelimiter {
    pub(crate) const fn byte(self) -> u8 {
        match self {
            Self::Comma => b',',
            Self::Semicolon => b';',
            Self::Tab => b'\t',
        }
    }
}

#[doc = "Supported quote conventions for CSV cells."]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CsvQuote {
    #[doc = "Double-quoted cells with doubled double quotes as escapes."]
    #[default]
    Double,
    #[doc = "Single-quoted cells with doubled single quotes as escapes."]
    Single,
    #[doc = "Quote characters are ordinary text."]
    None,
}

impl CsvQuote {
    pub(crate) const fn byte(self) -> Option<u8> {
        match self {
            Self::Double => Some(b'"'),
            Self::Single => Some(b'\''),
            Self::None => None,
        }
    }
}
