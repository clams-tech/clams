#![doc = r" Typed book settings stored as versioned JSON records with optimistic revisions."]

use serde::{Serialize, de::DeserializeOwned};

use super::{
    Deserialize, MAX_DURABLE_COUNTER, Revision, StorageError, encoded_len, validate_counter,
};

#[doc = r" Current persisted schema version for setting payloads."]
pub const SETTING_VERSION: u32 = 1;
#[doc = r" Maximum UTF-8 bytes in one setting key."]
pub const MAX_SETTING_KEY_BYTES: usize = 128;
#[doc = r" Maximum UTF-8 bytes in one persisted setting JSON value."]
pub const MAX_SETTING_VALUE_BYTES: usize = 1024 * 1024;

#[doc = r" One typed, revisioned book setting stored in `settings`."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct SettingRecord {
    #[doc = r" Stable setting namespace key."]
    pub key: String,
    #[doc = r" Setting payload schema version."]
    pub version: u32,
    #[doc = r" Versioned JSON payload."]
    pub value_json: String,
    #[doc = r" Monotonic optimistic-concurrency revision (starts at 1)."]
    pub revision: Revision,
}

impl SettingRecord {
    #[doc = r" Encodes a typed setting value into a revisioned record."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Fails if JSON serialization fails or key/value bounds are exceeded."]
    pub fn from_json<T: Serialize>(
        key: impl Into<String>,
        version: u32,
        revision: Revision,
        value: &T,
    ) -> Result<Self, StorageError> {
        let value_json = serde_json::to_string(value)
            .map_err(|error| StorageError::backend("encoding setting JSON", error))?;
        let record = Self {
            key: key.into(),
            version,
            value_json,
            revision,
        };
        record.validate()?;
        Ok(record)
    }

    #[doc = r" Decodes the stored JSON payload into `T`."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid-input / corruption error if the JSON payload cannot decode as `T`."]
    pub fn decode_json<T: DeserializeOwned>(&self) -> Result<T, StorageError> {
        serde_json::from_str(&self.value_json).map_err(StorageError::corrupt_because(
            "decoding stored setting JSON",
        ))
    }

    #[doc = r" Validates key length, version, revision, and JSON syntax/size bounds."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects empty or oversized keys, zero version, out-of-range revisions, or invalid/oversized JSON."]
    pub fn validate(&self) -> Result<(), StorageError> {
        if self.key.is_empty()
            || self.key.len() > MAX_SETTING_KEY_BYTES
            || self.key.trim() != self.key
            || self.key.chars().any(char::is_control)
        {
            return Err(StorageError::InvalidInput(
                "setting key must be non-empty, trimmed, control-free, and within byte limits"
                    .to_owned(),
            ));
        }
        if self.version == 0 {
            return Err(StorageError::InvalidInput(
                "setting version must be non-zero".to_owned(),
            ));
        }
        if self.revision.0 == 0 || self.revision.0 > MAX_DURABLE_COUNTER {
            return Err(StorageError::InvalidInput(format!(
                "setting {} revision must be between 1 and the durable counter maximum",
                self.key
            )));
        }
        validate_counter(self.revision.0, "setting revision")?;
        if self.value_json.len() > MAX_SETTING_VALUE_BYTES {
            return Err(StorageError::LimitExceeded {
                resource: "setting JSON bytes",
                maximum: u64::try_from(MAX_SETTING_VALUE_BYTES).unwrap_or(u64::MAX),
                actual: encoded_len(&self.value_json)?,
            });
        }
        let _: serde_json::Value = serde_json::from_str(&self.value_json).map_err(
            StorageError::invalid_because("setting payload must be valid JSON"),
        )?;
        Ok(())
    }
}
