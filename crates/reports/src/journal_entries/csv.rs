#![doc = r" General journal-entry CSV encoding."]

use std::io::{self, Write};

use chrono::{DateTime, Utc};
use clams_ledger::{JournalId, LineId};
use thiserror::Error;

mod encoding;
use encoding::validate_csv_timestamp;

use super::JournalEntriesReport;

#[doc = r" Engine-independent provenance attached to an accepted-generation CSV."]
#[doc = r""]
#[doc = r" Identifiers and range bounds describe the exact snapshot used to construct"]
#[doc = r" rows. This type has no storage or engine dependency."]
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct JournalCsvProvenance {
    #[doc = r" Accepted generation identity."]
    pub generation_id: String,
    #[doc = r" Root data revision containing account overrides and exclusions."]
    pub root_revision: u64,
    #[doc = r" Inclusive UTC lower range bound, if supplied."]
    pub from: Option<String>,
    #[doc = r" Exclusive UTC upper range bound, if supplied."]
    pub to: Option<String>,
}

mod records;
pub use records::JournalCsvEvidenceSummary;
mod writer;
pub use writer::JournalEntriesCsvWriter;

#[doc = r" Columns in the stable general journal CSV interchange format."]
pub const CSV_COLUMNS: [&str; 25] = [
    "timestamp_utc",
    "journal_id",
    "line_id",
    "posting_id",
    "account_id",
    "account_label",
    "connection_id",
    "connection_label",
    "instrument_kind",
    "instrument_id",
    "instrument_label",
    "asset_id",
    "asset_code",
    "unit",
    "side",
    "amount",
    "posting_role",
    "record_type",
    "report_status",
    "input_coverage",
    "evidence",
    "tags",
    "note",
    "network",
    "event_id",
];

#[doc = r" A failure to export a journal-entry report as CSV."]
#[derive(Debug, Error)]
pub enum CsvError {
    #[doc = r" The encoded CSV would exceed the caller's output-byte budget."]
    #[error("journal-entry CSV exceeds the output limit of {maximum} bytes")]
    OutputLimitExceeded {
        #[doc = r" Inclusive maximum encoded byte count."]
        maximum: u64,
    },
    #[doc = r" Retained evidence writes do not match the summary promised in the report record."]
    #[error(
        "CSV {kind} evidence count does not match summary: expected {expected}, wrote {actual}"
    )]
    EvidenceCountMismatch {
        #[doc = r" Evidence record kind."]
        kind: &'static str,
        #[doc = r" Count promised by the report metadata."]
        expected: u64,
        #[doc = r" Count actually supplied to the writer."]
        actual: u64,
    },
    #[doc = r" Evidence was supplied after posting rows began."]
    #[error("CSV evidence records must be written before posting rows")]
    EvidenceAfterPosting,
    #[doc = r" A final scan summary requires the accepted-generation provenance record."]
    #[error("CSV scan summary requires accepted-generation provenance")]
    MissingProvenance,
    #[doc = r" Structured report or evidence metadata could not be encoded as JSON."]
    #[error("could not encode journal-entry CSV evidence")]
    EvidenceEncode(#[source] serde_json::Error),
    #[doc = r" A journal timestamp cannot be represented by RFC 3339's four-digit year."]
    #[error("journal `{journal_id}` timestamp {timestamp} is outside CSV year range 0000..9999")]
    TimestampOutOfRange {
        #[doc = r" Journal containing the unsupported timestamp."]
        journal_id: JournalId,
        #[doc = r" Full ledger timestamp that cannot be encoded in this CSV format."]
        timestamp: DateTime<Utc>,
    },
    #[doc = r" Incremental batches were not supplied in stable report row order."]
    #[error("CSV row `{journal_id}`/`{line_id}` at {timestamp} is not in ascending report order")]
    OutOfOrder {
        #[doc = r" Journal containing the out-of-order row."]
        journal_id: JournalId,
        #[doc = r" Line containing the out-of-order row."]
        line_id: LineId,
        #[doc = r" Timestamp of the out-of-order row."]
        timestamp: DateTime<Utc>,
    },
    #[doc = r" The header or a data record could not be encoded or written."]
    #[error("could not encode journal-entry CSV")]
    Encode {
        #[doc = r" CSV or underlying writer error."]
        #[source]
        source: csv::Error,
    },
    #[doc = r" The completed CSV stream could not be flushed to the supplied writer."]
    #[error("could not flush journal-entry CSV")]
    Flush {
        #[doc = r" Underlying writer error."]
        #[source]
        source: io::Error,
    },
}

#[doc = r" Writes a report in the stable general journal CSV format."]
#[doc = r""]
#[doc = r" Values are emitted as raw interchange data. In particular, identifiers and"]
#[doc = r" labels are not altered to mitigate spreadsheet formulas. Callers opening an"]
#[doc = r" untrusted export in a spreadsheet are responsible for that application's"]
#[doc = r" import policy. Records use CRLF line endings, timestamps use RFC 3339 UTC,"]
#[doc = r" and amounts retain their declared exact decimal scale. CSV timestamps are"]
#[doc = r" limited to years `0000..9999`, as required by the four-digit RFC 3339 year."]
#[doc = r""]
#[doc = r" The first data record always carries report status and complete caller-supplied"]
#[doc = r" coverage details, so empty, incomplete, and unknown reports remain explicit."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns [`CsvError::TimestampOutOfRange`] when any row cannot use an"]
#[doc = r" RFC 3339 four-digit year. Both checks cover the whole report before writing."]
#[doc = r" Encoding, write, and final flush failures preserve their source."]
pub fn write_journal_entries_csv<W: Write>(
    report: &JournalEntriesReport,
    writer: W,
) -> Result<(), CsvError> {
    for row in report.rows() {
        validate_csv_timestamp(row)?;
    }
    let mut csv = JournalEntriesCsvWriter::try_new(
        writer,
        report.coverage(),
        JournalCsvEvidenceSummary::empty(),
    )?;
    csv.write_report_rows(report)?;
    csv.finish()
}

