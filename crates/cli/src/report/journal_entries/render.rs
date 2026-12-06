#![doc = r" JSON of the journal entries report and its display limits."]

use std::{io, io::Write as _};

use clams_engine::JournalEntriesReceipt;
use clams_rates::FiatCode;
use clams_reports::journal_entries::JournalEntryRow;
use serde::Serialize;

use crate::{
    report::{fiat::FiatPricer, journal_entries::DISPLAY_BYTES},
    storage::CliResult,
};

pub(super) fn json_receipt(
    read: &clams_engine::EngineRead<'_>,
    receipt: &JournalEntriesReceipt,
    fiats: &[FiatCode],
    window: crate::report::pagination::PageWindow,
    next: Option<&str>,
) -> CliResult<String> {
    let mut output = CappedBytes::new(DISPLAY_BYTES);
    let mut pricer = FiatPricer::default();
    let sliced = window.slice(receipt.report.rows());
    let next_command = (!receipt.issues.is_empty()).then_some("clams journals issues list");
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
            "from": receipt.report.range().start().map(clams_ledger::Timestamp::to_rfc3339),
            "to": receipt.report.range().end().map(clams_ledger::Timestamp::to_rfc3339),
            "endpoints_inclusive": false,
        },
        "journal_count": receipt.report.journal_count(),
        "total_rows": receipt.report.rows().len(),
        "row_count": sliced.len(),
        "next": next,
        "next_command": next_command,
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
    for (index, row) in sliced.iter().enumerate() {
        if index != 0 {
            write_display_bytes(&mut output, b",")?;
        }
        let valuations = if fiats.is_empty() {
            None
        } else {
            let items = [(Some(row.asset_code()), row.amount().value())];
            Some(pricer.value_items(read, fiats, row.timestamp(), &items, None)?)
        };
        write_json(
            &mut output,
            &ReportRow {
                row,
                fiat_valuations: valuations.as_ref(),
            },
        )?;
    }
    write_display_bytes(&mut output, b"],\"issues\":")?;
    write_json(
        &mut output,
        &crate::report::issues_json(read, &receipt.issues)?,
    )?;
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

struct ReportRow<'a> {
    row: &'a JournalEntryRow,
    fiat_valuations: Option<&'a serde_json::Map<String, serde_json::Value>>,
}

impl Serialize for ReportRow<'_> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct as _;
        let row = self.row;
        let field_count = if self.fiat_valuations.is_some() {
            23
        } else {
            22
        };
        let mut record = serializer.serialize_struct("JournalEntry", field_count)?;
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
        record.serialize_field(
            "amount",
            &crate::report::lots::json::amount_json(row.amount()),
        )?;
        record.serialize_field("posting_role", row.role().as_str())?;
        record.serialize_field("tags", row.tags())?;
        record.serialize_field("note", &row.note())?;
        if let Some(valuations) = self.fiat_valuations {
            record.serialize_field("fiat_valuations", valuations)?;
        }
        record.end()
    }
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

pub(super) const fn display_limit_message() -> &'static str {
    "complete-range display exceeds its journal, row, evidence, or byte limit; narrow --from/--to or use --output FILE for CSV"
}

pub(super) const fn coverage_name(coverage: clams_reports::InputCoverage) -> &'static str {
    match coverage {
        clams_reports::InputCoverage::Complete => "complete",
        clams_reports::InputCoverage::Partial => "partial",
        clams_reports::InputCoverage::Unknown | _ => "unknown",
    }
}
