#![doc = "Runs bounded Bitcoin portfolio samples for separate networks in one offline read."]

mod csv;
mod human;
mod json;
mod selection;

use clams_engine::{
    CancellationToken, EngineRead, LocalEngine, LocalEngineFactory, LotsError,
    PortfolioHistoryRequest,
};
use clams_reports::balance_history::CalendarError;
use clams_storage_sqlite::api::journal::JournalReadLimits;

use super::{history, journal_entries::parse_bound, lots::report_networks};
use crate::{args::report::PortfolioHistoryArgs, storage::CliResult};

pub(super) fn run(
    args: &PortfolioHistoryArgs,
    json_output: bool,
    cancellation: &CancellationToken,
) -> CliResult<String> {
    let engine = LocalEngine::open(&crate::args::data_root(), &LocalEngineFactory::default())?;
    let read = engine.read()?;
    let request = request(args, &read)?;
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
    if let Some(output) = &args.output {
        let records = csv::records(&receipts);
        return super::csv_export::export(
            &read,
            output,
            "clams.portfolio-history-csv.v1",
            json_output,
            |writer| clams_engine::report_csv::write_csv_records(writer, records),
        );
    }
    if json_output {
        json::render(&receipts, &request, args)
    } else {
        human::render(&receipts, &request, args)
    }
}

fn request(
    args: &PortfolioHistoryArgs,
    read: &EngineRead<'_>,
) -> CliResult<PortfolioHistoryRequest> {
    Ok(PortfolioHistoryRequest {
        fiat: crate::setup::reporting_fiat(read, args.fiat.as_deref())?,
        method: read.lot_method(args.selection.method.map(Into::into))?,
        network: None,
        from: parse_bound("--from", Some(&args.from))?.ok_or("--from is required")?,
        to: parse_bound("--to", Some(&args.to))?.ok_or("--to is required")?,
        timezone: history::timezone(&args.tz)?,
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
