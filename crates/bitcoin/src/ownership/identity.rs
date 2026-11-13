#![doc = r" Identity."]

use std::fmt;

use super::OwnershipError;

pub(super) const MAX_SOURCE_ID_BYTES: usize = 256;

pub(super) const MAX_EVIDENCE_RECORD_BYTES: usize = 256;

#[doc = r" A validated opaque identifier for one observation source."]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SourceId(pub(super) String);

impl SourceId {
    #[doc = r" Validates an opaque source identifier."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`OwnershipError`] when the value is empty, untrimmed, contains"]
    #[doc = r" a control character, or exceeds 256 UTF-8 bytes."]
    pub fn try_new(value: &str) -> Result<Self, OwnershipError> {
        validate_bounded_text(value, MAX_SOURCE_ID_BYTES, TextKind::SourceId)?;
        Ok(Self(value.to_owned()))
    }

    #[doc = r" Returns the source identifier text."]
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for SourceId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

#[doc = r" A stable reference to one record supplied by a source."]
#[derive(
    Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(
    try_from = "crate::archive::ArchiveEvidence",
    into = "crate::archive::ArchiveEvidence"
)]
pub struct EvidenceRef {
    pub(super) source: SourceId,
    pub(super) record: String,
}

impl TryFrom<crate::archive::ArchiveEvidence> for EvidenceRef {
    type Error = OwnershipError;

    fn try_from(value: crate::archive::ArchiveEvidence) -> Result<Self, Self::Error> {
        Self::try_new(SourceId::try_new(&value.source)?, &value.record)
    }
}

impl From<EvidenceRef> for crate::archive::ArchiveEvidence {
    fn from(value: EvidenceRef) -> Self {
        Self {
            source: value.source.0,
            record: value.record,
        }
    }
}

impl fmt::Display for EvidenceRef {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}:{}", self.source, self.record)
    }
}

impl EvidenceRef {
    #[doc = r" Validates a source-local record reference."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`OwnershipError`] when `record` is empty, untrimmed, contains a"]
    #[doc = r" control character, or exceeds 256 UTF-8 bytes."]
    pub fn try_new(source: SourceId, record: &str) -> Result<Self, OwnershipError> {
        validate_bounded_text(record, MAX_EVIDENCE_RECORD_BYTES, TextKind::EvidenceRecord)?;
        Ok(Self {
            source,
            record: record.to_owned(),
        })
    }

    #[doc = r" Returns the source that supplied this record."]
    #[must_use]
    pub const fn source(&self) -> &SourceId {
        &self.source
    }

    #[doc = r" Returns the source-local record reference."]
    #[must_use]
    pub fn record(&self) -> &str {
        &self.record
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) enum TextKind {
    SourceId,
    EvidenceRecord,
}

impl TextKind {
    pub(super) const fn label(self) -> &'static str {
        match self {
            Self::SourceId => "source id",
            Self::EvidenceRecord => "evidence record",
        }
    }
}

pub(super) fn validate_bounded_text(
    value: &str,
    maximum: usize,
    kind: TextKind,
) -> Result<(), OwnershipError> {
    if value.is_empty() {
        return Err(OwnershipError::EmptyText {
            field: kind.label(),
        });
    }
    if value.len() > maximum {
        return Err(OwnershipError::TextTooLarge {
            field: kind.label(),
            actual: value.len(),
            maximum,
        });
    }
    if value.trim() != value {
        return Err(OwnershipError::UntrimmedText {
            field: kind.label(),
        });
    }
    if value.chars().any(char::is_control) {
        return Err(OwnershipError::ControlCharacter {
            field: kind.label(),
        });
    }
    Ok(())
}
