#![doc = "Core Lightning snapshot request."]
use super::{MAX_SNAPSHOT_RECORDS, RequestError};
use serde::{Deserialize, Deserializer, Serialize, de};

#[doc = r" A bounded native history snapshot request."]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SnapshotRequest {
    #[doc = r" Maximum number of rows accepted from this one response."]
    max_records: u32,
}

impl<'de> Deserialize<'de> for SnapshotRequest {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Repr {
            max_records: u32,
        }
        let value = Repr::deserialize(deserializer)?;
        Self::new(value.max_records).map_err(de::Error::custom)
    }
}

impl SnapshotRequest {
    #[doc = r" Constructs a snapshot request with a bounded row cap."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects a cap outside `1..=MAX_SNAPSHOT_RECORDS`."]
    pub const fn new(max_records: u32) -> Result<Self, RequestError> {
        if max_records == 0 || max_records > MAX_SNAPSHOT_RECORDS {
            return Err(RequestError);
        }
        Ok(Self { max_records })
    }

    #[doc = r" Maximum number of rows accepted from this response."]
    #[must_use]
    pub const fn max_records(self) -> u32 {
        self.max_records
    }
}
