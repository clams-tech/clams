#![doc = r" Journal metadata canonical encoding, tag validation and note search normalisation."]

use super::{EventMetadata, EventTag, MAX_EVENT_TAGS, MAX_INGEST_DERIVED_BYTES, StorageError};

#[doc = r" Returns the Unicode-lowercase form used by substring filters."]
#[must_use]
pub fn normalize_event_note_search(value: &str) -> String {
    value.to_lowercase()
}

pub(super) fn validate_tags(tags: &[String]) -> Result<(), StorageError> {
    if tags.len() > MAX_EVENT_TAGS {
        return Err(StorageError::LimitExceeded {
            resource: "journal tags",
            maximum: crate::api::checked_size_u64(MAX_EVENT_TAGS, "journal tag maximum")?,
            actual: crate::api::checked_size_u64(tags.len(), "journal tag count")?,
        });
    }
    for tag in tags {
        EventTag::require_canonical(tag)
            .map_err(|error| StorageError::InvalidInput(format!("journal tag: {error}")))?;
    }
    if tags.windows(2).any(|pair| {
        pair.first()
            .zip(pair.get(1))
            .is_none_or(|(first, second)| first >= second)
    }) {
        return Err(invalid("journal tags must be sorted and unique"));
    }
    Ok(())
}

pub(super) fn canonical_pair(pair: &str) -> bool {
    let Some(quote) = pair.strip_prefix("BTC-") else {
        return false;
    };
    !quote.is_empty()
        && quote.len() <= 16
        && quote
            .bytes()
            .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit())
}

pub(super) fn encoded_metadata_len(record: &EventMetadata) -> Result<u64, StorageError> {
    let mut bytes = u64::try_from(record.event_id.as_str().len())
        .map_err(StorageError::invalid_because(
            "journal identifier length is not representable",
        ))?
        .saturating_add(64);
    bytes = bytes.saturating_add(crate::api::checked_size_u64(
        record.note.as_ref().map_or(0, String::len),
        "journal note length",
    )?);
    for tag in &record.tags {
        bytes = bytes.saturating_add(crate::api::checked_size_u64(
            tag.len(),
            "journal tag length",
        )?);
    }
    for adjustment in &record.account_adjustments {
        let adjustment_bytes = crate::api::checked_size_u64(
            adjustment.line_id.as_str().len(),
            "journal adjustment identity length",
        )?
        .checked_add(crate::api::checked_size_u64(
            adjustment.journal_id.as_str().len(),
            "adjusted journal identity length",
        )?)
        .and_then(|bytes| bytes.checked_add(48))
        .ok_or_else(|| limit(u64::MAX))?;
        bytes = bytes.saturating_add(adjustment_bytes);
    }
    if let Some(value) = &record.btc_fiat_override {
        let pair_bytes = crate::api::checked_size_u64(value.pair.len(), "journal pair length")?
            .checked_add(20)
            .ok_or_else(|| limit(u64::MAX))?;
        bytes = bytes.saturating_add(pair_bytes);
    }
    if let Some(treatment) = &record.tax_treatment {
        let extra = match treatment {
            super::EventTaxTreatment::NonRealization | super::EventTaxTreatment::WriteOff => 16,
            super::EventTaxTreatment::CarryoverBasis { pair, .. } => {
                crate::api::checked_size_u64(pair.len(), "carryover pair length")?
                    .checked_add(64)
                    .ok_or_else(|| limit(u64::MAX))?
            }
        };
        bytes = bytes.saturating_add(extra);
    }
    if record.custody.is_some() {
        bytes = bytes.saturating_add(48);
    }
    Ok(bytes)
}

pub(super) fn invalid(message: &'static str) -> StorageError {
    StorageError::InvalidInput(message.to_owned())
}

pub(super) const fn limit(actual: u64) -> StorageError {
    StorageError::LimitExceeded {
        resource: "event metadata change bytes",
        maximum: MAX_INGEST_DERIVED_BYTES,
        actual,
    }
}
