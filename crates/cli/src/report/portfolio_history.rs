#![doc = "Runs bounded Bitcoin portfolio samples for separate networks in one offline read."]

mod csv;
mod document;
mod json;
mod selection;

use clams_engine::{
    CancellationToken, EngineRead, LotsError, PortfolioHistoryRequest,
    api::journal::JournalReadLimits,
};
use clams_reports::balance_history::CalendarError;

use super::{
    history,
    lots::report_networks,
    output_file::Destination,
    pagination::{DEFAULT_SERIES_LIMIT, PageWindow},
};
use crate::{args::report::PortfolioHistoryArgs, storage::CliResult};

pub(super) fn run(
    args: &PortfolioHistoryArgs,
    json_output: bool,
    cancellation: &CancellationToken,
) -> CliResult<String> {
    let timezone = history::timezone(&args.tz)?;
    let parsed_from =
        crate::time_input::parse_optional("--from", args.from.as_deref(), Some(timezone))?;
    let parsed_to = crate::time_input::parse_optional("--to", args.to.as_deref(), Some(timezone))?;
    let engine = crate::book::open()?;
    let read = engine.read()?;
    let request = request(args, &read, parsed_from, parsed_to, timezone)?;
    let networks = report_networks(&read, args.selection.network.as_deref())?;
    let mut receipts = Vec::with_capacity(networks.len());
    for network in networks {
        let mut selected = request.clone();
        selected.network = Some(network);
        let receipt = read
            .portfolio_history(&selected, cancellation)
            .map_err(read_error)?;
        receipts.push(receipt);
    }
    match super::output_file::destination(&args.output)? {
        Some(Destination::Csv(output)) => {
            let records = csv::records(&receipts);
            super::output_file::csv(
                &read,
                output,
                "clams.portfolio-history-csv.v1",
                json_output,
                |writer| clams_engine::report_file::write_csv_records(writer, records),
            )
        }
        Some(Destination::Pdf { path, paper }) => super::output_file::pdf(
            &read,
            path,
            paper,
            "clams.portfolio-history-pdf.v1",
            json_output,
            document::TITLE,
            document::sections(&receipts, &request, args),
        ),
        None => display_report(&receipts, &request, args, json_output),
    }
}

fn display_report(
    receipts: &[clams_engine::PortfolioHistoryReceipt],
    request: &PortfolioHistoryRequest,
    args: &PortfolioHistoryArgs,
    json_output: bool,
) -> CliResult<String> {
    let (generation, root_revision) = receipts.first().map_or((0, 0), |receipt| {
        (receipt.generation.generation.0, receipt.root_revision.0)
    });
    let window = PageWindow::decode(
        "portfolio history",
        generation,
        root_revision,
        args.limit,
        Some(DEFAULT_SERIES_LIMIT),
        args.cursor.as_deref(),
    )?;
    let max_samples = receipts
        .iter()
        .map(|receipt| receipt.report.samples.len())
        .max()
        .unwrap_or(0);
    let next = window.next_cursor("portfolio history", generation, root_revision, max_samples)?;
    if json_output {
        json::render(receipts, request, args, window, next.as_deref())
    } else if crate::presentation::plain() {
        let rendered = json::render(receipts, request, args, window, next.as_deref())?;
        let value: serde_json::Value = serde_json::from_str(&rendered)?;
        Ok(crate::presentation::plain_record(&value))
    } else {
        let mut text =
            super::document::text(document::TITLE, document::sections(receipts, request, args))?;
        if let Some(cursor) = next.as_deref() {
            crate::presentation::push_continuation(&mut text, cursor);
        }
        Ok(text)
    }
}

fn request(
    args: &PortfolioHistoryArgs,
    read: &EngineRead<'_>,
    parsed_from: Option<clams_ledger::Timestamp>,
    parsed_to: Option<clams_ledger::Timestamp>,
    timezone: clams_ledger::Zone,
) -> CliResult<PortfolioHistoryRequest> {
    let policy_args = args
        .selection
        .rules
        .clone()
        .into_policy_args(args.selection.method, Some(args.tz.clone()));
    let policy =
        super::gains_policy::effective(&read.settings()?, args.selection.method, &policy_args)?;
    let (from, to) = history::resolve_range(read, parsed_from, parsed_to)?;
    Ok(PortfolioHistoryRequest::new(
        crate::setup::reporting_fiat(read, args.fiat.as_deref())?,
        policy,
        from,
        to,
        timezone,
        args.interval.into(),
        history::MAX_HISTORY_SAMPLES,
    )
    .with_read_limits(JournalReadLimits::default()))
}

fn read_error(error: LotsError) -> Box<dyn std::error::Error> {
    if matches!(
        error,
        LotsError::Calendar(CalendarError::SampleLimitExceeded { .. })
    ) {
        crate::failure::context(
            "portfolio history exceeds 10,000 calendar samples; reduce the range or use a coarser interval",
        )(error)
    } else {
        Box::new(error)
    }
}
