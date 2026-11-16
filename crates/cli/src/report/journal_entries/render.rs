#![doc = r" JSON and human rendering of the journal entries report."]

use std::{fmt, fmt::Write as _, io, io::Write as _};

use clams_engine::JournalEntriesReceipt;
use clams_reports::journal_entries::JournalEntryRow;
use serde::Serialize;

use crate::report::evidence::evidence_text;
use crate::{report::journal_entries::DISPLAY_BYTES, storage::CliResult};

pub(super) fn json_receipt(receipt: &JournalEntriesReceipt) -> CliResult<String> {
    let mut output = CappedBytes::new(DISPLAY_BYTES);
    let header = ::serde_json::json!({
        "schema": "clams.journal-entries.v1",
        "status": receipt.report.status().as_str(),
        "coverage": {
            "input": coverage_name(receipt.coverage.input()),
            "issues": receipt.coverage.issues().len(),
            "summary": receipt.coverage.summary().map(|summary| ::serde_json::json!({
                "skipped": summary.skipped(),
                "needs_review": summary.needs_review(),
                "failed": summary.failed(),
                "audit_reference": summary.audit_reference(),
            })),
        },
        "range": {
            "from_inclusive": receipt.report.range().start().map(|value| value.to_rfc3339()),
            "to_exclusive": receipt.report.range().end().map(|value| value.to_rfc3339()),
        },
        "journal_count": receipt.report.journal_count(),
        "row_count": receipt.report.rows().len(),
        "provenance": {
            "generation": receipt.generation,
            "root_revision": receipt.root_revision,
            "published": receipt.published,
            "scanned_journals": receipt.scanned_journals,
            "excluded_journals": receipt.excluded_journals,
            "issue_evidence_complete": receipt.issue_evidence_complete,
        },
    });
    write_json(&mut output, &header)?;
    output.bytes.pop();
    write_display_bytes(&mut output, b",\"rows\":[")?;
    for (index, row) in receipt.report.rows().iter().enumerate() {
        if index != 0 {
            write_display_bytes(&mut output, b",")?;
        }
        write_json(&mut output, &ReportRow(row))?;
    }
    write_display_bytes(&mut output, b"],\"issues\":")?;
    write_json(&mut output, &receipt.issues)?;
    write_display_bytes(&mut output, b"}")?;
    Ok(String::from_utf8(output.into_inner())?)
}

fn write_json(output: &mut CappedBytes, value: &impl Serialize) -> CliResult<()> {
    if let Err(error) = serde_json::to_writer(&mut *output, value) {
        if output.exceeded {
            return Err(display_limit_message().into());
        }
        return Err(error.into());
    }
    Ok(())
}

fn write_display_bytes(output: &mut CappedBytes, bytes: &[u8]) -> CliResult<()> {
    if let Err(error) = output.write_all(bytes) {
        if output.exceeded {
            return Err(display_limit_message().into());
        }
        return Err(error.into());
    }
    Ok(())
}

struct ReportRow<'a>(&'a JournalEntryRow);

impl Serialize for ReportRow<'_> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct as _;
        let row = self.0;
        let mut record = serializer.serialize_struct("JournalEntry", 22)?;
        record.serialize_field("timestamp", &row.timestamp().to_rfc3339())?;
        record.serialize_field("journal_id", row.journal_id().as_str())?;
        record.serialize_field("event_id", &row.event_id())?;
        record.serialize_field("line_id", row.line_id().as_str())?;
        record.serialize_field("posting_id", row.posting_id().as_str())?;
        record.serialize_field("account_id", &row.account_id().to_string())?;
        record.serialize_field("account_label", row.account_label())?;
        record.serialize_field("connection_id", &row.connection_id().to_string())?;
        record.serialize_field("connection_label", row.connection_label())?;
        record.serialize_field("instrument_kind", row.instrument_kind())?;
        record.serialize_field("instrument_id", &row.instrument_id())?;
        record.serialize_field("instrument_label", &row.instrument_label())?;
        record.serialize_field(
            "network",
            row.network().unwrap_or(clams_reports::UNSCOPED_NETWORK),
        )?;
        record.serialize_field("connection_deleted", &row.connection_deleted())?;
        record.serialize_field("asset_id", &row.asset_id().to_string())?;
        record.serialize_field("asset_code", row.asset_code())?;
        record.serialize_field("unit", row.unit())?;
        record.serialize_field("side", row.side().as_str())?;
        record.serialize_field("amount", &row.amount().to_string())?;
        record.serialize_field("posting_role", row.role().as_str())?;
        record.serialize_field("tags", row.tags())?;
        record.serialize_field("note", &row.note())?;
        record.end()
    }
}

pub(super) fn human_receipt(receipt: &JournalEntriesReceipt) -> CliResult<String> {
    let mut output = CappedText {
        text: String::new(),
        maximum: DISPLAY_BYTES,
        exceeded: false,
    };
    let result = write_human_receipt(&mut output, receipt);
    if matches!(result, Err(RenderError::Format(_))) && output.exceeded {
        return Err(display_limit_message().into());
    }
    result?;
    Ok(output.text.trim_end().to_owned())
}

fn write_human_receipt(
    output: &mut CappedText,
    receipt: &JournalEntriesReceipt,
) -> Result<(), RenderError> {
    write_human_header(output, receipt)?;
    if receipt.report.rows().is_empty() {
        writeln!(output, "No posting rows in this range.")?;
    }
    for row in receipt.report.rows() {
        write_human_row(output, row)?;
    }
    write_human_retained_evidence(output, receipt)
}

fn write_human_header(
    output: &mut CappedText,
    receipt: &JournalEntriesReceipt,
) -> Result<(), RenderError> {
    writeln!(output, "{TITLE}")?;
    for (label, value) in header_fields(receipt) {
        writeln!(output, "{label}: {value}")?;
    }
    Ok(())
}

#[doc = "The title of the journal entries report."]
pub(super) const TITLE: &str = "Journal entries";

#[doc = "The range, status, coverage, counts and provenance of the report."]
pub(super) fn header_fields(receipt: &JournalEntriesReceipt) -> Vec<(&'static str, String)> {
    let range = receipt.report.range();
    vec![
        (
            "Range",
            format!(
                "[{}, {})",
                range
                    .start()
                    .map_or_else(|| "-infinity".to_owned(), |v| v.to_rfc3339()),
                range
                    .end()
                    .map_or_else(|| "+infinity".to_owned(), |v| v.to_rfc3339()),
            ),
        ),
        ("Status", receipt.report.status().as_str().to_owned()),
        (
            "Coverage",
            coverage_name(receipt.coverage.input()).to_owned(),
        ),
        (
            "Journals",
            format!(
                "{} selected; {} scanned; {} excluded",
                receipt.report.journal_count(),
                receipt.scanned_journals,
                receipt.excluded_journals,
            ),
        ),
        ("Rows", receipt.report.rows().len().to_string()),
        (
            "Generation",
            format!(
                "{} (root revision {})",
                receipt.generation.0, receipt.root_revision.0,
            ),
        ),
        (
            "Issue evidence complete",
            receipt.issue_evidence_complete.to_string(),
        ),
    ]
}

fn write_human_retained_evidence(
    output: &mut CappedText,
    receipt: &JournalEntriesReceipt,
) -> Result<(), RenderError> {
    writeln!(output, "Issues ({} retained):", receipt.issues.len())?;
    for issue in &receipt.issues {
        writeln!(
            output,
            "  id={} kind={} evidence={}",
            serde_json::to_string(&issue.id)?,
            serde_json::to_string(&issue.kind)?,
            evidence_text(&issue.bytes)?,
        )?;
    }
    Ok(())
}

#[doc = "The instrument id and label that follow an instrument kind, or nothing."]
pub(super) fn instrument_suffix(row: &JournalEntryRow) -> String {
    let id = row.instrument_id();
    match (id.is_empty(), row.instrument_label()) {
        (true, _) => String::new(),
        (false, Some(label)) => format!(":{id} ({label})"),
        (false, None) => format!(":{id}"),
    }
}

fn write_human_row(output: &mut impl fmt::Write, row: &JournalEntryRow) -> Result<(), RenderError> {
    write!(
        output,
        "{}  journal={} line={} posting={} account={} ({}) connection={} ({}){} instrument={}{} asset={} ({}, {}) {} {} role={}",
        row.timestamp().to_rfc3339(),
        row.journal_id(),
        row.line_id(),
        row.posting_id(),
        row.account_id(),
        row.account_label(),
        row.connection_id(),
        row.connection_label(),
        if row.connection_deleted() {
            " [deleted]"
        } else {
            ""
        },
        row.instrument_kind(),
        instrument_suffix(row),
        row.asset_code(),
        row.asset_id(),
        row.unit(),
        row.side().as_str(),
        row.amount(),
        row.role().as_str(),
    )?;
    if !row.tags().is_empty() {
        write!(output, " tags={}", row.tags().join(","))?;
    }
    if let Some(note) = row.note() {
        write!(output, " note={}", serde_json::to_string(note)?)?;
    }
    writeln!(
        output,
        " network={}",
        row.network().unwrap_or(clams_reports::UNSCOPED_NETWORK)
    )
    .map_err(Into::into)
}

struct CappedBytes {
    bytes: Vec<u8>,
    maximum: usize,
    exceeded: bool,
}

impl CappedBytes {
    const fn new(maximum: usize) -> Self {
        Self {
            bytes: Vec::new(),
            maximum,
            exceeded: false,
        }
    }

    fn into_inner(self) -> Vec<u8> {
        self.bytes
    }
}

impl io::Write for CappedBytes {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > self.maximum.saturating_sub(self.bytes.len()) {
            self.exceeded = true;
            return Err(io::Error::other(
                "journal entries display byte limit exceeded",
            ));
        }
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[derive(Debug)]
enum RenderError {
    Format(fmt::Error),
    Json(serde_json::Error),
}

impl fmt::Display for RenderError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Format(_) => formatter.write_str("could not format journal entries"),
            Self::Json(_) => formatter.write_str("could not render retained journal evidence"),
        }
    }
}

impl std::error::Error for RenderError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Format(error) => Some(error),
            Self::Json(error) => Some(error),
        }
    }
}

impl From<fmt::Error> for RenderError {
    fn from(error: fmt::Error) -> Self {
        Self::Format(error)
    }
}

impl From<serde_json::Error> for RenderError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

struct CappedText {
    text: String,
    maximum: usize,
    exceeded: bool,
}

impl fmt::Write for CappedText {
    fn write_str(&mut self, value: &str) -> fmt::Result {
        if value.len() > self.maximum.saturating_sub(self.text.len()) {
            self.exceeded = true;
            return Err(fmt::Error);
        }
        self.text.push_str(value);
        Ok(())
    }
}

pub(super) const fn display_limit_message() -> &'static str {
    "complete-range display exceeds its journal, row, evidence, or byte limit; narrow --from/--to or use --output FILE for CSV"
}

pub(super) const fn coverage_name(coverage: clams_reports::InputCoverage) -> &'static str {
    match coverage {
        clams_reports::InputCoverage::Complete => "complete",
        clams_reports::InputCoverage::Partial => "partial",
        clams_reports::InputCoverage::Unknown => "unknown",
    }
}
