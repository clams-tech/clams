#![doc = "River statement policy: the retained ownership and asset context for one managed River account."]

use crate::StatementEventCorrection;
use clams_core::river::RiverStatementContext;
use serde::{Deserialize, Serialize};

#[doc = r" Explicit retained context for one managed River account."]
#[doc = r""]
#[doc = r" The account rules come from the connection's policy when journals are processed, not from this record."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RiverStatementPolicy {
    #[doc = r" Caller-established ownership, Bitcoin identity and activity network."]
    pub context: RiverStatementContext,
    #[doc = "The explicitly selected community field mapping, when supplied."]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mapping: Option<clams_source::csv_mapping::CsvMapping>,
}

#[doc = r" One bounded import of an exact Account Activity file, committed once under its content identity."]
#[non_exhaustive]
#[derive(Debug, Clone)]
pub struct RiverImportRequest {
    #[doc = r" Caller-supplied import time."]
    pub imported_at_millis: i64,
    #[doc = r" Original Account Activity CSV bytes, never normalized before retention."]
    pub original: Vec<u8>,
    #[doc = r" Retained ownership and asset context."]
    pub policy: RiverStatementPolicy,
    #[doc = r" Explicit accepted source replacements; an empty list authorizes no changes."]
    pub corrections: Vec<StatementEventCorrection>,
}

impl RiverImportRequest {
    #[doc = r" Creates a River statement import request with no corrections."]
    #[must_use]
    pub const fn new(
        imported_at_millis: i64,
        original: Vec<u8>,
        policy: RiverStatementPolicy,
    ) -> Self {
        Self {
            imported_at_millis,
            original,
            policy,
            corrections: Vec::new(),
        }
    }

    #[doc = r" Authorizes replacing previously imported events matching `corrections`."]
    #[must_use]
    pub fn with_corrections(mut self, corrections: Vec<StatementEventCorrection>) -> Self {
        self.corrections = corrections;
        self
    }
}

#[doc = r" Import failure. A decode failure stores nothing; composition failures occur after raw archival."]
#[non_exhaustive]
#[derive(Debug, thiserror::Error)]
pub enum RiverImportError {
    #[doc = r" Persistent state or compare-and-set failure."]
    #[error(transparent)]
    Storage(#[from] clams_storage_sqlite::api::StorageError),
    #[doc = r" The file is not a supported River export and was not stored."]
    #[error(transparent)]
    Decode(#[from] clams_source::river::RiverDecodeError),
    #[doc = r" The raw archive remains available under the requested archive identity."]
    #[error(transparent)]
    Composition(#[from] clams_core::river::RiverCompositionError),
    #[doc = r" Retained policy encoding failed."]
    #[error(transparent)]
    Encoding(#[from] serde_json::Error),
    #[doc = r" Bounded input or explicit correction authority is invalid."]
    #[error("{0}")]
    Invalid(&'static str),
}
