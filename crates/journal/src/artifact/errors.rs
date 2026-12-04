#![doc = "Errors for reading and validating journal artifacts."]
use super::{ArtifactCoverage, Error, IdError, JournalError, fmt};

use std::num::TryFromIntError;

use clams_ledger::AmountError;

#[doc = r" Artifact validation or caller staging failure."]
#[non_exhaustive]
#[derive(Debug)]
pub enum ArtifactReadError<VisitError> {
    #[doc = r" The immutable artifact was corrupt, unsupported, or outside its limits."]
    Artifact(ArtifactError),
    #[doc = r" The caller's journal staging callback failed."]
    Visit(VisitError),
}

impl<VisitError: fmt::Display> fmt::Display for ArtifactReadError<VisitError> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Artifact(error) => error.fmt(formatter),
            Self::Visit(error) => write!(formatter, "artifact staging callback failed: {error}"),
        }
    }
}

impl<VisitError> std::error::Error for ArtifactReadError<VisitError>
where
    VisitError: std::error::Error + 'static,
{
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Artifact(error) => Some(error),
            Self::Visit(error) => Some(error),
        }
    }
}

#[doc = r" A typed failure decoding or constructing an exact persisted artifact amount."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ArtifactAmountError {
    #[doc = r" Persisted decimal precision did not fit in `u8`."]
    #[error("persisted amount precision out of range")]
    Precision(#[from] TryFromIntError),
    #[doc = r" Exact ledger amount validation failed."]
    #[error(transparent)]
    Amount(#[from] AmountError),
}

#[doc = r" A typed failure wrapping a non-amount persisted artifact conversion error."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{0}")]
pub struct ArtifactDataError(String);

#[doc = r" A journal generation validation, encoding, adapter, or filesystem failure."]
#[non_exhaustive]
#[derive(Debug, Error)]
pub enum ArtifactError {
    #[doc = r" Descriptor field was unsafe, empty, or too long."]
    #[error("invalid artifact descriptor: {0}")]
    InvalidDescriptor(&'static str),
    #[doc = r" One or more resource limits were zero or internally inconsistent."]
    #[error("artifact limits must be non-zero and one whole journal must fit in a bounded batch")]
    InvalidLimits,
    #[doc = r" An input exceeded a configured resource limit."]
    #[error("artifact {resource} exceeds configured limit {limit}")]
    LimitExceeded {
        #[doc = r" Name of the bounded resource."]
        resource: &'static str,
        #[doc = r" Inclusive configured limit."]
        limit: u64,
    },
    #[doc = r" Stored schema or row content was invalid."]
    #[error("invalid artifact schema or row: {0}")]
    InvalidData(&'static str),
    #[doc = r" Stored schema or row content was invalid because a conversion failed."]
    #[error("invalid artifact schema or row: {message}")]
    InvalidDataSource {
        #[doc = r" The invalid content."]
        message: &'static str,
        #[doc = r" The conversion failure."]
        #[source]
        source: ArtifactDataError,
    },
    #[doc = r" Concrete adapter operation failed."]
    #[error("artifact adapter failed while {operation}: {message}")]
    Adapter {
        #[doc = r" Operation which failed."]
        operation: &'static str,
        #[doc = r" Sanitized concrete adapter error."]
        message: String,
    },
    #[doc = r" A persisted identifier was invalid."]
    #[error(transparent)]
    Id(#[from] IdError),
    #[doc = r" A reconstructed journal failed exact ledger validation."]
    #[error(transparent)]
    Journal(#[from] JournalError),
    #[doc = r" An exact persisted amount was invalid."]
    #[error("invalid exact artifact amount")]
    Amount(#[source] ArtifactAmountError),
    #[doc = r" A query, cursor, metadata record, or live overlay was invalid."]
    #[error("invalid journal query or metadata: {0}")]
    InvalidQuery(&'static str),
}

impl ArtifactError {
    #[doc = r" Builds a `map_err` constructor for invalid stored content that keeps the conversion failure as the source."]
    pub fn invalid_data_because<E: fmt::Display>(message: &'static str) -> impl FnOnce(E) -> Self {
        move |source| Self::InvalidDataSource {
            message,
            source: ArtifactDataError(source.to_string()),
        }
    }

    #[doc = r" Wraps the failure which rejected an exact amount."]
    #[must_use]
    pub fn amount(source: impl Into<ArtifactAmountError>) -> Self {
        Self::Amount(source.into())
    }

    #[doc = r" Wraps a concrete adapter failure without coupling this contract to that adapter."]
    pub fn adapter(operation: &'static str, error: impl fmt::Display) -> Self {
        Self::Adapter {
            operation,
            message: error.to_string(),
        }
    }
}

impl fmt::Display for ArtifactCoverage {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

pub(super) const fn validate_label(field: &'static str, value: &str) -> Result<(), ArtifactError> {
    if value.is_empty() || value.len() > 256 {
        return Err(ArtifactError::InvalidDescriptor(field));
    }
    Ok(())
}

pub(super) fn validate_artifact_id(value: &str) -> Result<(), ArtifactError> {
    if value.is_empty()
        || value.len() > 128
        || value == "."
        || value == ".."
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
    {
        return Err(ArtifactError::InvalidDescriptor("artifact ID"));
    }
    Ok(())
}
