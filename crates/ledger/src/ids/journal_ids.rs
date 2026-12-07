#![doc = r" Validated opaque journal, line, and posting identifiers."]

use std::fmt;
use std::str::FromStr;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::IdError;

#[doc = r" An opaque, caller-supplied identity for one logical journal group."]
#[doc = r""]
#[doc = r" Callers must assign a stable, collision-free namespace across unrelated"]
#[doc = r" sources and streams. When multiple source observations describe one logical"]
#[doc = r" event, callers should correlate them before assigning this identifier. The"]
#[doc = r" ledger treats the value as opaque and never parses embedded namespaces."]
#[doc = r""]
#[doc = r" A journal ID may contain Unicode, but must be trimmed, nonempty, and free of"]
#[doc = r" Unicode control characters. Validation takes linear time in its UTF-8 length."]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct JournalId(String);

#[doc = r" A precise error returned while validating opaque journal identifier text."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum JournalIdError {
    #[doc = r" The identifier is empty."]
    #[error("journal id must not be empty")]
    Empty,
    #[doc = r" The identifier has leading or trailing whitespace."]
    #[error("journal id must not have leading or trailing whitespace")]
    Untrimmed,
    #[doc = r" The identifier contains a Unicode control character."]
    #[error("journal id must not contain control characters")]
    ControlCharacter,
}

impl JournalId {
    #[doc = r" Validates and stores opaque journal identifier text."]
    #[doc = r""]
    #[doc = r" Empty values, leading or trailing whitespace, and Unicode control"]
    #[doc = r" characters are rejected. No arbitrary length limit is imposed."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`JournalIdError`] for an empty, untrimmed, or control-bearing"]
    #[doc = r" value."]
    pub fn try_from_text(value: &str) -> Result<Self, JournalIdError> {
        if value.is_empty() {
            return Err(JournalIdError::Empty);
        }
        if value.trim() != value {
            return Err(JournalIdError::Untrimmed);
        }
        if value.chars().any(char::is_control) {
            return Err(JournalIdError::ControlCharacter);
        }
        Ok(Self(value.to_owned()))
    }

    #[doc = r" Validates and stores an opaque journal identifier."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`IdError`] when `value` is empty, untrimmed, or contains a"]
    #[doc = r" Unicode control character."]
    pub fn new(value: &str) -> Result<Self, IdError> {
        Self::try_from_text(value).map_err(|error| match error {
            JournalIdError::Empty => IdError::EmptyJournalId,
            JournalIdError::Untrimmed => IdError::UntrimmedJournalId,
            JournalIdError::ControlCharacter => IdError::JournalIdControlCharacter,
        })
    }

    #[doc = r" Returns the opaque journal identifier text."]
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for JournalId {
    type Err = IdError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::new(value)
    }
}

impl fmt::Display for JournalId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

impl TryFrom<String> for JournalId {
    type Error = IdError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::new(&value)
    }
}

#[doc = r" A stable identifier for one posting line within a journal group."]
#[doc = r""]
#[doc = r" Line identifiers contain one or more printable, non-space ASCII bytes."]
#[doc = r" Validation takes linear time in the supplied length."]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct LineId(String);

impl LineId {
    #[doc = r" Validates and stores a posting line identifier."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`IdError`] when `value` is empty or contains anything except"]
    #[doc = r" printable, non-space ASCII."]
    pub fn new(value: &str) -> Result<Self, IdError> {
        if value.is_empty() {
            return Err(IdError::EmptyLineId);
        }
        if !value.bytes().all(|byte| byte.is_ascii_graphic()) {
            return Err(IdError::InvalidLineIdCharacter);
        }
        Ok(Self(value.to_owned()))
    }

    #[doc = r" Returns the line identifier text."]
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for LineId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for LineId {
    type Err = IdError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::new(value)
    }
}

impl TryFrom<String> for LineId {
    type Error = IdError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        value.parse()
    }
}

#[doc = r" A deterministic compact identity for one posting line in a journal group."]
#[doc = r""]
#[doc = r" Its 25-character ASCII `po_<22-char>` representation hashes the journal ID"]
#[doc = r" and line ID with length framing so distinct pairs never collide."]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PostingId(String);

impl PostingId {
    #[doc = r" Constructs a compact 25-character ASCII posting identity from validated journal and line IDs."]
    #[must_use]
    pub fn new(journal_id: &JournalId, line_id: &LineId) -> Self {
        let jid = journal_id.as_str().as_bytes();
        let lid = line_id.as_str().as_bytes();
        let jid_len = u64::try_from(jid.len()).unwrap_or(u64::MAX).to_be_bytes();
        let lid_len = u64::try_from(lid.len()).unwrap_or(u64::MAX).to_be_bytes();
        let hash = super::sha256::digest_16(&[b"clams:posting:v1:", &jid_len, jid, &lid_len, lid]);
        Self(format!("po_{}", URL_SAFE_NO_PAD.encode(hash)))
    }

    #[doc = r" Returns the stable posting identity text."]
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for PostingId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}
