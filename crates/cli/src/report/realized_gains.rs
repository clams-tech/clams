#![doc = "Runs realized gains with automatic assets, bounded display and explicit CSV destinations."]

mod document;
mod render;
mod rows;

use clams_engine::{
    CancellationToken, RealizedGainsCsvRequest, RealizedGainsRequest,
    api::journal::JournalReadLimits,
};
use clams_reports::realized_gains::{GainsLimits, GainsRange};

use super::{output_file::Destination, pagination::PageWindow};
use crate::{args::report::RealizedGainsArgs, storage::CliResult};

const MAX_ROWS_PER_DISPOSAL: usize = 100_000;
const MAX_COVERAGE_ISSUES: usize = 10_000;
const MAX_DISPOSALS: u64 = 1_000_000;
const MAX_TOTAL_ROWS: u64 = 4_000_000;

pub(super) fn run(
    args: &RealizedGainsArgs,
    json_output: bool,
    cancellation: &CancellationToken,
) -> CliResult<String> {
    let zone = args
        .policy
        .tz
        .as_deref()
        .map(super::history::timezone)
        .transpose()?;
    let range = GainsRange::try_new(
        crate::time_input::parse_optional("--from", args.from.as_deref(), zone)?,
        crate::time_input::parse_optional("--to", args.to.as_deref(), zone)?,
    )?;
    let mut engine = crate::book::open()?;
    let policy =
        super::gains_policy::effective(&engine.read()?.settings()?, args.method, &args.policy)?;
    let limits = GainsLimits::try_new(
        MAX_ROWS_PER_DISPOSAL,
        MAX_COVERAGE_ISSUES,
        MAX_DISPOSALS,
        MAX_TOTAL_ROWS,
    )?;
    let request = RealizedGainsRequest::new(
        crate::setup::reporting_fiat(&engine.read()?, args.fiat.as_deref())?,
        policy,
        range,
        limits,
    )
    .with_network(args.network.clone())
    .with_read_limits(JournalReadLimits::default());
    let destination = super::output_file::destination(&args.output)?;
    if let Some(Destination::Csv(output)) = destination {
        let target = crate::presentation::OutputTarget::prepare(output)?;
        let csv_request = RealizedGainsCsvRequest::new(
            request,
            target.path().to_path_buf(),
            uuid::Uuid::new_v4(),
            crate::limits::MAX_REPORT_FILE_BYTES,
        );
        let receipt = engine.write_realized_gains_csv(&csv_request, cancellation)?;
        let destination = target.commit()?;
        return render::csv_receipt(&receipt, &destination, json_output);
    }
    let read = engine.read()?;
    let receipts = read.realized_gains(&request, cancellation)?;
    if let Some(Destination::Pdf { path, paper }) = destination {
        return super::output_file::pdf(
            &read,
            path,
            paper,
            "clams.realized-gains-pdf.v1",
            json_output,
            document::TITLE,
            document::sections(&receipts, args.btc_unit, document::RowDisplay::All)?,
        );
    }
    let (generation, root_revision) = receipts.first().map_or((0, 0), |receipt| {
        (receipt.generation.generation.0, receipt.root_revision.0)
    });
    let window = PageWindow::decode(
        "realized gains",
        generation,
        root_revision,
        args.limit,
        Some(super::pagination::DEFAULT_ROWS_LIMIT),
        args.cursor.as_deref(),
    )?;
    let max_rows = receipts
        .iter()
        .map(|receipt| receipt.rows().len())
        .max()
        .unwrap_or(0);
    let next = if args.summary_only {
        None
    } else {
        window.next_cursor("realized gains", generation, root_revision, max_rows)?
    };
    if json_output {
        render::bounded_document(&receipts, args.summary_only, window, next.as_deref())
    } else if crate::presentation::plain() {
        let rendered =
            render::bounded_document(&receipts, args.summary_only, window, next.as_deref())?;
        let value: serde_json::Value = serde_json::from_str(&rendered)?;
        Ok(crate::presentation::plain_record(&value))
    } else {
        let display = if args.summary_only {
            document::RowDisplay::SummaryOnly
        } else {
            document::RowDisplay::Page(window)
        };
        let mut text = super::document::text(
            document::TITLE,
            document::sections(&receipts, args.btc_unit, display)?,
        )?;
        if let Some(cursor) = next.as_deref() {
            crate::presentation::push_continuation(&mut text, cursor);
        }
        Ok(text)
    }
}
