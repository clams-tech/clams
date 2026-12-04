#![doc = "Size limits of journal frames and the encoded length they imply."]
use super::{ArtifactError, JournalEnvelope, JournalId, JournalOrigin, Posting};

fn frame_size_u64(value: usize) -> Result<u64, ArtifactError> {
    u64::try_from(value).map_err(ArtifactError::invalid_data_because(
        "journal frame size exceeds u64",
    ))
}

#[doc = r" Decode and encode limits for one indivisible journal frame."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JournalFrameLimits {
    #[doc = r" Maximum bytes following the frame-length prefix."]
    pub max_frame_bytes: u64,
    #[doc = r" Maximum posting rows in one journal."]
    pub max_postings: usize,
    #[doc = r" Maximum UTF-8 bytes in a journal or line identifier."]
    pub max_string_bytes: usize,
}

impl JournalFrameLimits {
    #[doc = r" Constructs explicit decode and encode limits for one journal frame."]
    #[must_use]
    pub const fn new(max_frame_bytes: u64, max_postings: usize, max_string_bytes: usize) -> Self {
        Self {
            max_frame_bytes,
            max_postings,
            max_string_bytes,
        }
    }
    pub(super) const fn validate(self) -> Result<Self, ArtifactError> {
        if self.max_frame_bytes == 0 || self.max_postings == 0 || self.max_string_bytes == 0 {
            return Err(ArtifactError::InvalidLimits);
        }
        Ok(self)
    }
}

#[doc = r" Returns the exact encoded frame length, including its eight-byte prefix."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns a limit error if the journal cannot fit the configured frame."]
pub fn encoded_journal_frame_len(
    envelope: &JournalEnvelope,
    limits: JournalFrameLimits,
) -> Result<u64, ArtifactError> {
    encoded_journal_frame_parts_len(
        envelope.id(),
        envelope.kind().as_str(),
        envelope.origin(),
        envelope.postings(),
        limits,
    )
}

#[doc = r" Measures a journal frame from borrowed posting fields, without reconstructing a group."]
#[doc = r""]
#[doc = r" Callers must separately establish whole-journal validity. The iterator is consumed"]
#[doc = r" once and stops immediately when a row, identifier, or frame byte bound is exceeded."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns invalid-limit, identity/origin validation, arithmetic overflow, or frame size errors."]
pub fn encoded_journal_frame_parts_len<'a>(
    journal_id: &JournalId,
    kind: &str,
    origin: &JournalOrigin,
    postings: impl IntoIterator<Item = &'a Posting>,
    limits: JournalFrameLimits,
) -> Result<u64, ArtifactError> {
    let limits = limits.validate()?;
    let string_limit = frame_size_u64(limits.max_string_bytes)?;
    let string_error = || ArtifactError::LimitExceeded {
        resource: "journal frame string bytes",
        limit: string_limit,
    };
    let bytes_error = || ArtifactError::LimitExceeded {
        resource: "journal frame bytes",
        limit: limits.max_frame_bytes,
    };
    let mut body = header_bytes(journal_id, kind, origin, limits, string_limit)?;
    for (index, posting) in postings.into_iter().enumerate() {
        if index >= limits.max_postings {
            return Err(ArtifactError::LimitExceeded {
                resource: "postings per journal frame",
                limit: frame_size_u64(limits.max_postings)?,
            });
        }
        if posting.line_id().as_str().len() > limits.max_string_bytes {
            return Err(string_error());
        }
        let line_bytes = frame_size_u64(posting.line_id().as_str().len())?;
        body = body
            .checked_add(4)
            .and_then(|bytes| bytes.checked_add(line_bytes))
            .and_then(|bytes| bytes.checked_add(36 * 3 + 1 + 16 + 1 + 1))
            .ok_or_else(bytes_error)?;
        if body > limits.max_frame_bytes {
            return Err(bytes_error());
        }
    }
    if body > limits.max_frame_bytes {
        return Err(bytes_error());
    }
    body.checked_add(8).ok_or_else(bytes_error)
}

#[doc = r" Validates header identifiers and sums the fixed header encoding with the leading tag."]
fn header_bytes(
    journal_id: &JournalId,
    kind: &str,
    origin: &JournalOrigin,
    limits: JournalFrameLimits,
    string_limit: u64,
) -> Result<u64, ArtifactError> {
    let string_error = || ArtifactError::LimitExceeded {
        resource: "journal frame string bytes",
        limit: string_limit,
    };
    let bytes_error = || ArtifactError::LimitExceeded {
        resource: "journal frame bytes",
        limit: limits.max_frame_bytes,
    };
    if journal_id.as_str().len() > limits.max_string_bytes {
        return Err(string_error());
    }
    if kind.is_empty() || kind.len() > 256 || kind.chars().any(char::is_control) {
        return Err(ArtifactError::InvalidData("invalid journal frame kind"));
    }
    if origin.canonical_entity_id().len() > limits.max_string_bytes
        || origin.canonical_kind().len() > limits.max_string_bytes
    {
        return Err(string_error());
    }
    let mut body = 1_u64;
    for part in [
        4,
        frame_size_u64(kind.len())?,
        4,
        frame_size_u64(origin.canonical_entity_id().len())?,
        4,
        frame_size_u64(origin.canonical_kind().len())?,
        4,
        frame_size_u64(journal_id.as_str().len())?,
        8,
        4,
        4,
    ] {
        body = body.checked_add(part).ok_or_else(bytes_error)?;
    }
    Ok(body)
}
