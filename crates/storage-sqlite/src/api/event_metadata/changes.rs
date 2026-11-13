#![doc = r" Prepared event metadata change sets and their validation."]

use super::{
    Deserialize, EventMetadata, MAX_DURABLE_COUNTER, MAX_INGEST_DERIVED_BYTES, MAX_PAGE_ROWS,
    Serialize, StorageError, encoded_metadata_len, invalid, limit,
};

#[doc = r" A bounded, atomic set of live event metadata replacements."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct PreparedEventMetadataChangeSet {
    #[doc = r" Strictly event-ID-ordered unique complete replacements; each stores its own `revision`, which callers set to the successor of the revision they read."]
    pub records: Vec<EventMetadata>,
}

impl PreparedEventMetadataChangeSet {
    #[doc = r" Validates bounds and canonical records."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid-input or limit errors for empty/excessive records, invalid or duplicate event metadata, or out-of-range revisions."]
    pub fn validate(&self) -> Result<(), StorageError> {
        if self.records.is_empty() {
            return Err(invalid("event metadata change set must not be empty"));
        }
        let change_count =
            crate::api::checked_size_u64(self.records.len(), "event metadata change count")?;
        if change_count > u64::from(MAX_PAGE_ROWS) {
            return Err(StorageError::LimitExceeded {
                resource: "event metadata changes",
                maximum: u64::from(MAX_PAGE_ROWS),
                actual: change_count,
            });
        }
        if self.records.windows(2).any(|pair| {
            pair.first()
                .zip(pair.get(1))
                .is_none_or(|(first, second)| first.event_id.as_str() >= second.event_id.as_str())
        }) {
            return Err(invalid(
                "event metadata changes must be strictly ordered by event ID",
            ));
        }
        let mut encoded_bytes = 0_u64;
        for record in &self.records {
            record.validate()?;
            if record.revision.0 == 0 || record.revision.0 > MAX_DURABLE_COUNTER {
                return Err(invalid(
                    "event metadata revision must be between 1 and the durable counter maximum",
                ));
            }
            encoded_bytes = encoded_bytes
                .checked_add(encoded_metadata_len(record)?)
                .ok_or_else(|| limit(u64::MAX))?;
        }
        if encoded_bytes > MAX_INGEST_DERIVED_BYTES {
            return Err(limit(encoded_bytes));
        }
        Ok(())
    }
}
