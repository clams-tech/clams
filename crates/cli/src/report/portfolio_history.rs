#![doc = "Runs bounded Bitcoin portfolio samples for separate networks in one offline read."]

mod csv;
mod document;
mod json;
mod selection;

use clams_engine::{CancellationToken, EngineRead, LotsError, PortfolioHistoryRequest};
use clams_reports::balance_history::CalendarError;
use clams_storage_sqlite::api::journal::JournalReadLimits;

use super::output_file::Destination;
use super::{history, lots::report_networks};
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
        None if json_output => json::render(&receipts, &request, args),
        None => super::document::text(
            document::TITLE,
            document::sections(&receipts, &request, args),
        ),
    }
}

fn request(
    args: &PortfolioHistoryArgs,
    read: &EngineRead<'_>,
    parsed_from: Option<clams_ledger::DateTime<clams_ledger::Utc>>,
    parsed_to: Option<clams_ledger::DateTime<clams_ledger::Utc>>,
    timezone: clams_ledger::Zone,
) -> CliResult<PortfolioHistoryRequest> {
    let policy = match args.selection.method {
        Some(method) => clams_lots::SelectionPolicy::from(method).into(),
        None => read.settings()?.effective_gains(),
    };
    let (from, to) = history::resolve_range(read, parsed_from, parsed_to)?;
    Ok(PortfolioHistoryRequest {
        fiat: crate::setup::reporting_fiat(read, args.fiat.as_deref())?,
        policy,
        network: None,
        from,
        to,
        timezone,
        interval: args.interval.into(),
        read_limits: JournalReadLimits::default(),
        max_samples: history::MAX_HISTORY_SAMPLES,
    })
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
