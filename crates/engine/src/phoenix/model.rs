#![doc = "Phoenix import model: explicit producer authority for the wallet-payment CSV."]

use crate::StatementEventCorrection;
use clams_core::phoenix::PhoenixStatementContext;
use clams_source::csv_mapping::CsvMapping;
use serde::{Deserialize, Serialize};

#[doc = r" Explicit authority for the exact wallet-payment CSV producer."]
#[doc = r""]
#[doc = r" This selects retained provenance and the required connection kind. It is"]
#[doc = r" not inferred from the CSV because Phoenix and Phoenixd exports share a"]
#[doc = r" compatible shape without carrying a producer marker."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum PhoenixStatementProducer {
    #[doc = r" Phoenix mobile wallet payment-history export."]
    Phoenix,
    #[doc = r" Phoenixd v0.9.1 successful-payment CSV export."]
    Phoenixd,
}

#[doc = r" Explicit retained interpretation policy for one owned Phoenix wallet."]
#[doc = r""]
#[doc = r" The account rules come from the connection's policy when journals are processed, not from this record."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PhoenixStatementPolicy {
    #[doc = r" Caller-asserted producer of the retained exact export bytes."]
    pub producer: PhoenixStatementProducer,
    #[doc = r" Caller-established ownership, asset, network and source binding."]
    pub context: PhoenixStatementContext,
    #[doc = "Explicit local column mapping, absent for the bundled producer export."]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mapping: Option<CsvMapping>,
}

#[doc = r" One bounded import of an exact export file, committed once under its content identity."]
#[non_exhaustive]
#[derive(Debug, Clone)]
pub struct PhoenixImportRequest {
    #[doc = r" Caller-supplied import time."]
    pub imported_at_millis: i64,
    #[doc = r" Exact original wallet-payment CSV bytes."]
    pub original: Vec<u8>,
    #[doc = r" Retained interpretation policy."]
    pub policy: PhoenixStatementPolicy,
    #[doc = r" Explicit accepted event replacements; empty authorizes no changes."]
    pub corrections: Vec<StatementEventCorrection>,
}

impl PhoenixImportRequest {
    #[doc = r" Creates a Phoenix statement import request with no corrections."]
    #[must_use]
    pub const fn new(
        imported_at_millis: i64,
        original: Vec<u8>,
        policy: PhoenixStatementPolicy,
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

#[doc = r" Phoenix archival or interpretation failure."]
#[non_exhaustive]
#[derive(Debug, thiserror::Error)]
pub enum PhoenixImportError {
    #[doc = r" Persistent state or compare-and-set failure."]
    #[error(transparent)]
    Storage(#[from] clams_storage_sqlite::api::StorageError),
    #[doc = r" The file failed to decode; nothing was stored."]
    #[error(transparent)]
    Decode(#[from] clams_source::phoenix::PhoenixDecodeError),
    #[doc = r" Original bytes remain retained after this composition failure."]
    #[error(transparent)]
    Composition(#[from] clams_core::phoenix::PhoenixCompositionError),
    #[doc = r" Retained policy or evidence encoding failed."]
    #[error(transparent)]
    Encoding(#[from] serde_json::Error),
    #[doc = r" The connection is configured for native sync, so CSV import is rejected."]
    #[error("Phoenixd connection already uses native sync; CSV statement import is not allowed")]
    ConnectionUsesNativeSync,
    #[doc = r" A bounded input or correction authority is invalid."]
    #[error("{0}")]
    Invalid(&'static str),
    #[doc = r" The wrapped failure, with the underlying cause kept for the error source chain."]
    #[error("{error}")]
    Caused {
        #[doc = r" The classified failure."]
        error: Box<Self>,
        #[doc = r" The lower-level failure which produced it."]
        #[source]
        source: crate::cause::CauseSource,
    },
}

impl crate::cause::Caused for PhoenixImportError {
    fn caused(error: Box<Self>, source: crate::cause::CauseSource) -> Self {
        Self::Caused { error, source }
    }

    fn wrapped(&self) -> Option<&Self> {
        match self {
            Self::Caused { error, .. } => Some(error),
            Self::Storage(_)
            | Self::Decode(_)
            | Self::Composition(_)
            | Self::Encoding(_)
            | Self::ConnectionUsesNativeSync
            | Self::Invalid(_) => None,
        }
    }
}

impl From<crate::statement::CorrectionError> for PhoenixImportError {
    fn from(error: crate::statement::CorrectionError) -> Self {
        Self::Invalid(error.message())
    }
}
