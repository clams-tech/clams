#![doc = "Correction errors: why caller-supplied correction authority cannot be applied to an import."]

use super::StatementEventCorrection;
use clams_journal::statement::{MAX_STATEMENT_EVENT_ID_BYTES, MAX_STATEMENT_POLICY_BYTES};
use clams_ledger::Revision;
use std::collections::BTreeMap;

#[doc = r" Why caller-supplied correction authority cannot be applied to a statement import."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CorrectionError {
    #[doc = r" A correction names an empty or oversized event identity."]
    IdentityBound,
    #[doc = r" Two corrections name the same event."]
    Duplicate,
    #[doc = r" The prior revision cannot be incremented."]
    RevisionOverflow,
    #[doc = r" A correction names an event the statement does not produce."]
    AbsentEvent,
}

impl CorrectionError {
    #[doc = r" The closed, content-free message importers report for this failure."]
    pub(crate) const fn message(self) -> &'static str {
        match self {
            Self::IdentityBound => "statement correction identity is empty or exceeds its bound",
            Self::Duplicate => "duplicate statement correction authority",
            Self::RevisionOverflow => "statement event revision overflow",
            Self::AbsentEvent => "statement correction names an absent event",
        }
    }
}

#[doc = r" Indexes correction authority by event identity, rejecting bad or repeated identities."]
pub(crate) fn pending_corrections(
    values: &[StatementEventCorrection],
) -> Result<BTreeMap<&str, Revision>, CorrectionError> {
    let mut result = BTreeMap::new();
    for correction in values {
        if correction.event_id.is_empty()
            || correction.event_id.len() > MAX_STATEMENT_EVENT_ID_BYTES
        {
            return Err(CorrectionError::IdentityBound);
        }
        if result
            .insert(correction.event_id.as_str(), correction.expected_revision)
            .is_some()
        {
            return Err(CorrectionError::Duplicate);
        }
    }
    Ok(result)
}

#[doc = r" The revision a replacement event takes after the reviewed prior revision."]
pub(crate) fn next_revision(expected: Option<Revision>) -> Result<u64, CorrectionError> {
    expected
        .unwrap_or_default()
        .checked_next()
        .map(|next| next.0)
        .ok_or(CorrectionError::RevisionOverflow)
}

#[doc = r" Requires every supplied correction to have been consumed by a produced event."]
pub(crate) fn require_all_applied(
    remaining: &BTreeMap<&str, Revision>,
) -> Result<(), CorrectionError> {
    if remaining.is_empty() {
        Ok(())
    } else {
        Err(CorrectionError::AbsentEvent)
    }
}

#[doc = r" Why a value could not be encoded within its archive bound."]
#[derive(Debug, thiserror::Error)]
pub enum BoundedEncodeError {
    #[doc = r" Serialization failed or the encoding exceeded the byte bound."]
    #[error("encoding failed or exceeds its byte bound")]
    Encoding(#[source] serde_json::Error),
    #[doc = r" The encoding was not valid UTF-8."]
    #[error("encoding is not valid UTF-8")]
    Utf8(#[source] std::string::FromUtf8Error),
}

#[doc = r" Maximum bytes of a statement import's encoded policy binding or row evidence binding."]
pub(crate) const MAX_POLICY_BYTES: usize = MAX_STATEMENT_POLICY_BYTES;

#[doc = r" Serializes `value` as JSON text no longer than `max_bytes`."]
pub(crate) fn encode_bounded(
    value: &impl serde::Serialize,
    max_bytes: usize,
) -> Result<String, BoundedEncodeError> {
    struct Bounded {
        bytes: Vec<u8>,
        max_bytes: usize,
    }
    impl std::io::Write for Bounded {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            if self.bytes.len().saturating_add(bytes.len()) > self.max_bytes {
                return Err(std::io::Error::other("encoding exceeds bound"));
            }
            self.bytes.extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut encoded = Bounded {
        bytes: Vec::with_capacity(max_bytes.min(1024)),
        max_bytes,
    };
    serde_json::to_writer(&mut encoded, value).map_err(BoundedEncodeError::Encoding)?;
    String::from_utf8(encoded.bytes).map_err(BoundedEncodeError::Utf8)
}
