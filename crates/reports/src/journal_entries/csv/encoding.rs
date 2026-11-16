#![doc = r" CSV row encoding and timestamp validation for journal entries."]

use chrono::{Datelike, SecondsFormat};
use std::io::Write;

use super::super::JournalEntryRow;
use super::CsvError;
use crate::InputCoverage;

pub(super) fn validate_csv_timestamp(row: &JournalEntryRow) -> Result<(), CsvError> {
    let timestamp = row.timestamp();
    if !(0..=9_999).contains(&timestamp.year()) {
        return Err(CsvError::TimestampOutOfRange {
            journal_id: row.journal_id().clone(),
            timestamp,
        });
    }
    Ok(())
}

pub(super) fn write_csv_row<W: Write>(
    csv: &mut csv::Writer<W>,
    row: &JournalEntryRow,
    status: &str,
    input_coverage: &str,
) -> Result<(), CsvError> {
    let timestamp = row.timestamp().to_rfc3339_opts(SecondsFormat::AutoSi, true);
    let account_id = row.account_id().to_string();
    let connection_id = row.connection_id().to_string();
    let instrument_id = row.instrument_id();
    let asset_id = row.asset_id().to_string();
    let amount = row.amount().to_string();
    let tags = row.tag_list();

    csv.write_record([
        timestamp.as_str(),
        row.journal_id().as_str(),
        row.line_id().as_str(),
        row.posting_id().as_str(),
        account_id.as_str(),
        row.account_label(),
        connection_id.as_str(),
        row.connection_label(),
        row.instrument_kind(),
        instrument_id.as_str(),
        row.instrument_label().unwrap_or_default(),
        asset_id.as_str(),
        row.asset_code(),
        row.unit(),
        row.side().as_str(),
        amount.as_str(),
        row.role().as_str(),
        "posting",
        status,
        input_coverage,
        "",
        tags.as_str(),
        row.note().unwrap_or_default(),
        row.network().unwrap_or(crate::UNSCOPED_NETWORK),
        row.event_id().unwrap_or_default(),
    ])
    .map_err(|source| CsvError::Encode { source })
}

pub(super) fn write_non_posting_record<W: Write>(
    csv: &mut csv::Writer<W>,
    record_type: &str,
    status: &str,
    input_coverage: &str,
    evidence: &str,
) -> Result<(), CsvError> {
    let mut record = vec![""; 17];
    record.extend([
        record_type,
        status,
        input_coverage,
        evidence,
        "",
        "",
        "",
        "",
    ]);
    csv.write_record(record)
        .map_err(|source| CsvError::Encode { source })
}

pub(super) const fn input_coverage_name(coverage: InputCoverage) -> &'static str {
    match coverage {
        InputCoverage::Complete => "complete",
        InputCoverage::Partial => "partial",
        InputCoverage::Unknown => "unknown",
    }
}

pub(super) const fn validate_evidence_count(
    kind: &'static str,
    expected: u64,
    actual: u64,
) -> Result<(), CsvError> {
    if expected == actual {
        Ok(())
    } else {
        Err(CsvError::EvidenceCountMismatch {
            kind,
            expected,
            actual,
        })
    }
}
