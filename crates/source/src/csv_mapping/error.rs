#![doc = "Reports layout, record selection and data interpretation failures."]

use crate::{Cause, csv_statement::CsvFault, custom::CustomMappingError};

#[doc = "Whole-file input rejected before any mapped row reaches a typed decoder."]
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CsvMappingDecodeError {
    #[doc = "A JSON export is malformed or the selected records have an unsupported shape."]
    #[error("invalid JSON import: {0}: {1}")]
    Json(&'static str, Cause),
    #[doc = "The supplied mapping violates its JSON or layout contract."]
    #[error(transparent)]
    Mapping(#[from] CustomMappingError),
    #[doc = "The headers are empty, duplicated or match no layout."]
    #[error("CSV headers match no layout; check the exact column names in the file and mapping")]
    Headers,
    #[doc = "More than one layout matches the same headers."]
    #[error(
        "CSV headers match multiple layouts; add required or excluded headers to distinguish the layouts"
    )]
    AmbiguousHeaders,
    #[doc = "A nonempty field does not match the explicit transformation's input format."]
    #[error(
        "CSV row {row_number} has an invalid value for mapped field {column}: {cause}; correct the export or mapping"
    )]
    Transform {
        #[doc = "One-based data record index, excluding the header."]
        row_number: u64,
        #[doc = "Canonical output name from the mapping."]
        column: String,
        #[doc = "Why the selected conversion rejected the cell."]
        #[source]
        cause: Cause,
    },
    #[doc = "An input bound was exceeded."]
    #[error("CSV exceeds {0} limit: {1}")]
    Limit(&'static str, Cause),
    #[doc = "The original bytes are malformed UTF-8 or CSV."]
    #[error("CSV syntax is invalid: {0}; re-export as UTF-8 CSV")]
    Syntax(Cause),
}

impl From<CsvFault> for CsvMappingDecodeError {
    fn from(fault: CsvFault) -> Self {
        match fault {
            CsvFault::Syntax(cause) => Self::Syntax(cause),
            CsvFault::Limit(name, cause) => Self::Limit(name, cause),
        }
    }
}
