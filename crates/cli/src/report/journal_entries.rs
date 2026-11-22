#![doc = r" The journal entries report command and its display bounds."]

use clams_engine::{
    CancellationToken, JournalEntriesCsvRequest, JournalEntriesReadError, JournalEntriesRequest,
};
use clams_ledger::{DateTime, Utc};
use clams_reports::journal_entries::{ReportRange, ReportStreamLimits};
use serde_json::json;

use super::output_file::Destination;
use crate::{
    args::report::JournalEntriesArgs,
    limits::{MAX_JOURNALS, MAX_POSTINGS_PER_JOURNAL, MAX_ROWS},
    storage::CliResult,
};

mod document;
mod render;
use render::{coverage_name, display_limit_message, json_receipt};

const DISPLAY_JOURNALS: u64 = 10_000;
const DISPLAY_ROWS: u64 = 100_000;
const DISPLAY_BYTES: usize = 16 * 1024 * 1024;
const DISPLAY_MATERIALIZED_BYTES: u64 = 16 * 1024 * 1024;

pub(super) fn run(args: &JournalEntriesArgs, json_output: bool) -> CliResult<String> {
    let range = parse_range(args)?;
    let destination = super::output_file::destination(&args.output)?;
    let limits = if matches!(destination, Some(Destination::Csv(_))) {
        ReportStreamLimits::try_new(MAX_JOURNALS, MAX_ROWS, MAX_POSTINGS_PER_JOURNAL)?
    } else {
        ReportStreamLimits::try_new(DISPLAY_JOURNALS, DISPLAY_ROWS, MAX_POSTINGS_PER_JOURNAL)?
    };
    let request = JournalEntriesRequest {
        range,
        limits,
        max_materialized_bytes: DISPLAY_MATERIALIZED_BYTES,
    };
    let engine = crate::book::open()?;
    let read = engine.read()?;
    let selection = crate::journals::selection(&args.filters, &engine, &read)?;
    let cancellation = CancellationToken::default();
    if let Some(Destination::Csv(output)) = destination {
        let target = crate::presentation::OutputTarget::prepare(output)?;
        let request = JournalEntriesCsvRequest {
            report: request,
            destination: target.path().to_path_buf(),
            operation_id: clams_ledger::Uuid::new_v4(),
            max_csv_bytes: crate::limits::MAX_REPORT_FILE_BYTES,
        };
        let receipt =
            read.write_journal_entries_csv_selected(&request, &selection, &cancellation)?;
        let shown = target.commit()?;
        return if json_output {
            Ok(crate::presentation::format_json(&json!({
                "schema": "clams.journal-entries-csv.v1",
                "destination": shown,
                "preserved_previous": receipt.csv.preserved_previous,
                "generation": receipt.generation,
                "root_revision": receipt.root_revision,
                "published": receipt.published,
                "status": receipt.csv.report_status.as_str(),
                "input_coverage": coverage_name(receipt.coverage.input()),
                "journal_count": receipt.csv.journal_count,
                "row_count": receipt.csv.row_count,
                "scanned_journals": receipt.scanned_journals,
                "excluded_journals": receipt.excluded_journals,
                "issue_count": receipt.csv.issue_count,
                    "issue_evidence_complete": receipt.csv.issue_evidence_complete,
                "file_bytes": receipt.csv.file_bytes,
            }))?)
        } else {
            Ok(format!(
                "Exported {} journals and {} posting rows ({}; coverage {}) to {}",
                receipt.csv.journal_count,
                receipt.csv.row_count,
                receipt.csv.report_status,
                coverage_name(receipt.coverage.input()),
                shown.display(),
            ))
        };
    }

    let receipt = match read.journal_entries_selected(&request, &selection, &cancellation) {
        Ok(receipt) => receipt,
        Err(JournalEntriesReadError::Limit { .. }) => {
            return Err(display_limit_message().into());
        }
        Err(error) => return Err(error.into()),
    };
    if let Some(Destination::Pdf { path, paper }) = destination {
        return super::output_file::pdf(
            &read,
            path,
            paper,
            "clams.journal-entries-pdf.v1",
            json_output,
            document::TITLE,
            document::sections(&receipt)?,
        );
    }
    if json_output {
        json_receipt(&receipt)
    } else if crate::presentation::plain() {
        let document: serde_json::Value = serde_json::from_str(&json_receipt(&receipt)?)?;
        Ok(crate::presentation::plain_record(&document))
    } else {
        super::document::text_within(
            document::TITLE,
            document::sections(&receipt)?,
            DISPLAY_BYTES,
        )
    }
}

fn parse_range(args: &JournalEntriesArgs) -> CliResult<ReportRange> {
    let from = parse_bound("--from", args.filters.from.as_deref())?;
    let to = parse_bound("--to", args.filters.to.as_deref())?;
    ReportRange::try_new(from, to).map_err(Into::into)
}

pub(crate) fn parse_bound(name: &str, value: Option<&str>) -> CliResult<Option<DateTime<Utc>>> {
    value
        .map(|value| {
            DateTime::parse_from_rfc3339(value)
                .map(|timestamp| timestamp.with_timezone(&Utc))
                .map_err(|error| format!("{name} must be an RFC 3339 timestamp: {error}"))
        })
        .transpose()
        .map_err(Into::into)
}
