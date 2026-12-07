#![doc = r" The journal entries report command and its display bounds."]

use clams_engine::{
    CancellationToken, JournalEntriesCsvRequest, JournalEntriesReadError, JournalEntriesRequest,
};
use clams_ledger::Timestamp;
use clams_reports::journal_entries::{ReportRange, ReportStreamLimits};
use serde_json::json;

use super::{output_file::Destination, pagination::PageWindow};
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

pub(super) fn run(
    args: &JournalEntriesArgs,
    json_output: bool,
    cancellation: &CancellationToken,
) -> CliResult<String> {
    let range = parse_range(args)?;
    let destination = super::output_file::destination(&args.output)?;
    let paged_display = destination.is_none() && (args.limit.is_some() || args.cursor.is_some());
    let limits = if matches!(destination, Some(Destination::Csv(_))) || paged_display {
        ReportStreamLimits::try_new(MAX_JOURNALS, MAX_ROWS, MAX_POSTINGS_PER_JOURNAL)?
    } else {
        ReportStreamLimits::try_new(DISPLAY_JOURNALS, DISPLAY_ROWS, MAX_POSTINGS_PER_JOURNAL)?
    };
    let request = JournalEntriesRequest::new(range, limits, DISPLAY_MATERIALIZED_BYTES);
    let engine = crate::book::open()?;
    let read = engine.read()?;
    let fiats = super::fiat::parse_or_configured(&read, &args.fiat)?;
    let mut selection = crate::journals::selection(&args.filters, &engine, &read)?;
    selection.order = args.order.into();
    if let Some(Destination::Csv(output)) = destination {
        return export_csv(
            &read,
            output,
            request,
            &selection,
            json_output,
            cancellation,
        );
    }
    if paged_display {
        return render_paged(
            &read,
            &request,
            &selection,
            args,
            &fiats,
            json_output,
            cancellation,
        );
    }

    let receipt = match read.journal_entries_selected(&request, &selection, cancellation) {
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
            document::sections(&receipt, args.btc_unit)?,
        );
    }
    let rows = receipt.report.rows();
    render_rows(
        &read,
        &RenderPage {
            receipt: &receipt,
            sliced: rows,
            total_rows: Some(rows.len()),
            fiats: &fiats,
            next: None,
            btc_unit: args.btc_unit,
            json_output,
        },
    )
}

struct RenderPage<'a> {
    receipt: &'a clams_engine::JournalEntriesReceipt,
    sliced: &'a [clams_reports::journal_entries::JournalEntryRow],
    total_rows: Option<usize>,
    fiats: &'a [clams_rates::FiatCode],
    next: Option<&'a str>,
    btc_unit: crate::args::report::BtcDisplayUnit,
    json_output: bool,
}

fn render_paged(
    read: &clams_engine::EngineRead<'_>,
    request: &JournalEntriesRequest,
    selection: &clams_engine::api::journal::JournalPageQuery,
    args: &JournalEntriesArgs,
    fiats: &[clams_rates::FiatCode],
    json_output: bool,
    cancellation: &CancellationToken,
) -> CliResult<String> {
    let generation = read.fresh_generation()?.generation.0;
    let root_revision = read.root_info()?.data_revision.0;
    let window = PageWindow::decode(
        "journal entries",
        generation,
        root_revision,
        args.limit,
        None,
        args.cursor.as_deref(),
    )?;
    let page = match read.journal_entries_page_selected(
        request,
        selection,
        window.offset,
        window.limit,
        cancellation,
    ) {
        Ok(page) => page,
        Err(JournalEntriesReadError::Limit { .. }) => {
            return Err(display_limit_message().into());
        }
        Err(error) => return Err(error.into()),
    };
    let local_window = PageWindow {
        offset: page.page_row_start,
        limit: page.page_row_limit,
    };
    let sliced = local_window.slice(page.receipt.report.rows());
    let next = window.next_cursor_after_count(
        "journal entries",
        page.receipt.generation.0,
        page.receipt.root_revision.0,
        sliced.len(),
        page.has_more,
    )?;
    let total_rows = (!page.has_more).then_some(window.offset.saturating_add(sliced.len()));
    render_rows(
        read,
        &RenderPage {
            receipt: &page.receipt,
            sliced,
            total_rows,
            fiats,
            next: next.as_deref(),
            btc_unit: args.btc_unit,
            json_output,
        },
    )
}

fn render_rows(read: &clams_engine::EngineRead<'_>, page: &RenderPage<'_>) -> CliResult<String> {
    if page.json_output {
        json_receipt(
            read,
            page.receipt,
            page.fiats,
            page.sliced,
            page.total_rows,
            page.next,
        )
    } else if crate::presentation::plain() {
        let document: serde_json::Value = serde_json::from_str(&json_receipt(
            read,
            page.receipt,
            page.fiats,
            page.sliced,
            page.total_rows,
            page.next,
        )?)?;
        Ok(crate::presentation::plain_record(&document))
    } else {
        let mut text = super::document::text_within(
            document::TITLE,
            document::sections_for_rows(page.receipt, page.sliced, page.btc_unit)?,
            DISPLAY_BYTES,
        )?;
        if let Some(cursor) = page.next {
            crate::presentation::push_continuation(&mut text, cursor);
        }
        Ok(text)
    }
}

fn parse_range(args: &JournalEntriesArgs) -> CliResult<ReportRange> {
    let from = parse_bound("--from", args.filters.criteria.from.as_deref())?;
    let to = parse_bound("--to", args.filters.criteria.to.as_deref())?;
    ReportRange::try_new(from, to).map_err(Into::into)
}

pub(crate) fn parse_bound(name: &str, value: Option<&str>) -> CliResult<Option<Timestamp>> {
    crate::time_input::parse_optional(name, value, None)
}

fn export_csv(
    read: &clams_engine::EngineRead<'_>,
    output: &std::path::Path,
    request: JournalEntriesRequest,
    selection: &clams_engine::api::journal::JournalPageQuery,
    json_output: bool,
    cancellation: &CancellationToken,
) -> CliResult<String> {
    let target = crate::presentation::OutputTarget::prepare(output)?;
    let request = JournalEntriesCsvRequest::new(
        request,
        target.path().to_path_buf(),
        uuid::Uuid::new_v4(),
        crate::limits::MAX_STREAMING_CSV_BYTES,
    );
    let receipt = read.write_journal_entries_csv_selected(&request, selection, cancellation)?;
    let shown = target.commit()?;
    let receipt_json = json!({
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
    });
    if json_output {
        Ok(crate::presentation::format_json(&receipt_json)?)
    } else if crate::presentation::plain() {
        Ok(crate::presentation::plain_record(&receipt_json))
    } else {
        Ok(format!(
            "Exported {} journals and {} posting rows ({}; coverage {}) to {}",
            receipt.csv.journal_count,
            receipt.csv.row_count,
            receipt.csv.report_status,
            coverage_name(receipt.coverage.input()),
            shown.display(),
        ))
    }
}
