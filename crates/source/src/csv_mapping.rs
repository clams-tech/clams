#![doc = "Maps CSV columns and JSON fields into typed statement records."]

mod decimal;
mod decode;
mod dialect;
mod error;
mod json;
mod layout;
mod statement;
mod transform;

pub use decimal::{DecimalFormat, NegativeNotation, PositiveNotation};
pub(crate) use decode::decode_rows;
pub use decode::{CsvLimits, CsvRow, CsvRows, decode_csv_rows};
pub use dialect::{CsvDelimiter, CsvDialect, CsvQuote};
pub use error::CsvMappingDecodeError;
pub(crate) use layout::validate_layouts;
pub use layout::{CsvColumn, CsvLayout, CsvMapping};
pub use statement::{StatementMapping, decode_statement_mapping};
pub use transform::CsvTransform;
