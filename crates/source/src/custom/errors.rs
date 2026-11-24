#![doc = "Custom statement and mapping errors."]
use super::CustomReviewReason;
use crate::Cause;
use crate::TimestampError;
use crate::csv_mapping::CsvMappingDecodeError;
use crate::csv_statement::CsvFault;
use crate::rfc3339::TimestampTextError;
#[doc = r" Invalid mapping input or structure."]
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CustomMappingError {
    #[doc = r" A raw or aggregate mapping bound was exceeded."]
    #[error("Custom mapping exceeds {0} limit: {1}")]
    Limit(&'static str, Cause),
    #[doc = "The mapping declares a schema version newer or older than this release runs."]
    #[error(
        "CSV mapping schema version {found} is not supported (this release supports {supported}); update Clams or use a compatible mapping"
    )]
    UnsupportedVersion {
        #[doc = "Schema version declared by the mapping document."]
        found: String,
        #[doc = "Version range supported by this release."]
        supported: &'static str,
    },
    #[doc = "The JSON syntax or fields failed to decode. Only schema names and the position are retained."]
    #[error("Custom mapping JSON is invalid: {0}")]
    Syntax(#[source] crate::JsonFault),
    #[doc = r" Mapping fields contradict the v1 contract."]
    #[error("Custom mapping structure is invalid: {0}")]
    Invalid(&'static str),
}

#[doc = r" Whole-file decoding failures; no partial statement is returned."]
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CustomDecodeError {
    #[doc = r" The supplied mapping is invalid."]
    #[error(transparent)]
    Mapping(#[from] CustomMappingError),
    #[doc = r" A caller-selected or hard statement bound was exceeded."]
    #[error("Custom CSV exceeds {0} limit: {1}")]
    Limit(&'static str, Cause),
    #[doc = r" Required referenced headers are missing, empty, or duplicated."]
    #[error(
        "Custom CSV has invalid headers; make every column the mapping names present exactly once in the header row. Nothing was imported"
    )]
    Headers,
    #[doc = "More than one layout matches the original header."]
    #[error(
        "Custom CSV headers match multiple layouts; make the layouts distinct. Nothing was imported"
    )]
    AmbiguousHeaders,
    #[doc = "A selected value fails its explicit transformation."]
    #[error(transparent)]
    Transform(CsvMappingDecodeError),
    #[doc = r" A valid header had no data rows; this does not prove empty history."]
    #[error("Custom CSV has no data rows; add the rows to import. Nothing was imported")]
    EmptyStatement,
    #[doc = "Input is invalid UTF-8 or malformed for the selected CSV dialect."]
    #[error(
        "Custom CSV syntax is invalid: {0}; re-export the file as UTF-8 CSV. Nothing was imported"
    )]
    Syntax(Cause),
}

impl From<CsvMappingDecodeError> for CustomDecodeError {
    fn from(error: CsvMappingDecodeError) -> Self {
        match error {
            CsvMappingDecodeError::Mapping(error) => Self::Mapping(error),
            CsvMappingDecodeError::Headers => Self::Headers,
            CsvMappingDecodeError::AmbiguousHeaders => Self::AmbiguousHeaders,
            CsvMappingDecodeError::Json(..) | CsvMappingDecodeError::Transform { .. } => {
                Self::Transform(error)
            }
            CsvMappingDecodeError::Limit(name, cause) => Self::Limit(name, cause),
            CsvMappingDecodeError::Syntax(cause) => Self::Syntax(cause),
        }
    }
}

impl From<CsvFault> for CustomDecodeError {
    fn from(fault: CsvFault) -> Self {
        match fault {
            CsvFault::Syntax(cause) => Self::Syntax(cause),
            CsvFault::Limit(name, cause) => Self::Limit(name, cause),
        }
    }
}

impl From<TimestampTextError> for CustomReviewReason {
    fn from(_: TimestampTextError) -> Self {
        Self::InvalidTimestamp
    }
}

impl From<TimestampError> for CustomReviewReason {
    fn from(_: TimestampError) -> Self {
        Self::InvalidTimestamp
    }
}

impl From<std::num::TryFromIntError> for CustomReviewReason {
    fn from(_: std::num::TryFromIntError) -> Self {
        Self::InvalidTimestamp
    }
}
