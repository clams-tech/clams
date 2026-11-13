#![doc = r" Metadata records, policy transitions and change sets with their validation."]

use super::{
    Deserialize, MAX_DURABLE_COUNTER, MAX_INGEST_DERIVED_BYTES, MAX_PAGE_ROWS, Revision, Serialize,
    StorageError, collect_unique, encoded_len,
};

#[doc = r" A typed metadata/rule object with a revision."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct MetadataRecord {
    #[doc = r" Stable namespaced metadata identity."]
    pub id: String,
    #[doc = r" Versioned metadata kind."]
    pub kind: String,
    #[doc = r" Encoding version."]
    pub version: u32,
    #[doc = r" Encoded metadata value."]
    pub value: Vec<u8>,
    #[doc = r" Sorted unique tags used by reverse indexes."]
    pub tags: Vec<String>,
    #[doc = r" Current object revision."]
    pub revision: Revision,
}

#[doc = r" Bounded atomic metadata/rule edit."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct MetadataChangeSet {
    #[doc = r" Replacement records; each stores its own `revision`, which callers set to the successor of the revision they read."]
    pub records: Vec<MetadataRecord>,
}

impl MetadataChangeSet {
    #[doc = r" Validates the complete request before allocation or persistence."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid-input or limit errors for invalid records, duplicate keys, or excessive operations or bytes."]
    pub fn validate(&self) -> Result<(), StorageError> {
        self.validate_bounds()?;
        collect_unique(
            self.records.iter().map(|record| record.id.as_str()),
            "metadata IDs",
        )?;
        for record in &self.records {
            let tag_count = super::checked_size_u64(record.tags.len(), "metadata tag count")?;
            if tag_count > u64::from(MAX_PAGE_ROWS) {
                return Err(StorageError::LimitExceeded {
                    resource: "metadata tags per record",
                    maximum: u64::from(MAX_PAGE_ROWS),
                    actual: tag_count,
                });
            }
            validate_revision(record.revision, &record.id)?;
            if record.tags.windows(2).any(|pair| {
                pair.first()
                    .zip(pair.get(1))
                    .is_none_or(|(first, second)| first >= second)
            }) {
                return Err(StorageError::InvalidInput(
                    "metadata tags must be sorted and unique".to_owned(),
                ));
            }
        }
        Ok(())
    }

    fn validate_bounds(&self) -> Result<(), StorageError> {
        let rows = self.records.len();
        let row_count = super::checked_size_u64(rows, "metadata operation record count")?;
        if row_count > u64::from(MAX_PAGE_ROWS) {
            return Err(StorageError::LimitExceeded {
                resource: "metadata operation records",
                maximum: u64::from(MAX_PAGE_ROWS),
                actual: row_count,
            });
        }
        let bytes = encoded_len(&self.records)?;
        if bytes > MAX_INGEST_DERIVED_BYTES {
            return Err(StorageError::LimitExceeded {
                resource: "metadata operation bytes",
                maximum: MAX_INGEST_DERIVED_BYTES,
                actual: bytes,
            });
        }
        Ok(())
    }
}

fn validate_revision(revision: Revision, id: &str) -> Result<(), StorageError> {
    if revision.0 == 0 || revision.0 > MAX_DURABLE_COUNTER {
        return Err(StorageError::InvalidInput(format!(
            "metadata {id} revision must be between 1 and the durable counter maximum"
        )));
    }
    Ok(())
}
