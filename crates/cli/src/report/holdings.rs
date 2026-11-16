#![doc = "Runs read-only Bitcoin holdings reports with automatic assets, cutoff and cached pricing."]

mod csv;
mod human;
mod json;
mod pdf;

use clams_engine::{HoldingsBreakdown, HoldingsRequest, LocalEngine, LocalEngineFactory};
use clams_reports::holdings::HoldingsLimits;
use clams_storage_sqlite::api::journal::JournalReadLimits;
use serde_json::json;

use super::output_file::Destination;
use super::{bounded::bounded_render, journal_entries::parse_bound, lots::report_networks};
use crate::{
    args::report::{HoldingsArgs, HoldingsBy},
    storage::CliResult,
};

const MAX_OUTPUT_ROWS: usize = 100_000;

pub(super) fn run(args: &HoldingsArgs, json_output: bool) -> CliResult<String> {
    let as_of = parse_bound("--as-of", args.as_of.as_deref())?
        .unwrap_or_else(|| std::time::SystemTime::now().into());
    let engine = LocalEngine::open(&crate::args::data_root(), &LocalEngineFactory::default())?;
    let read = engine.read()?;
    let fiat = crate::setup::reporting_fiat(&read, args.fiat.as_deref())?;
    let networks = report_networks(&read, args.selection.network.as_deref())?;
    let mut receipts = Vec::with_capacity(networks.len());
    for network in networks {
        receipts.push(read.holdings(&HoldingsRequest {
            fiat: fiat.clone(),
            method: read.lot_method(args.selection.method.map(Into::into))?,
            network: Some(network),
            as_of,
            read_limits: JournalReadLimits::default(),
            limits: HoldingsLimits::try_new(
                MAX_OUTPUT_ROWS,
                MAX_OUTPUT_ROWS,
                MAX_OUTPUT_ROWS,
                MAX_OUTPUT_ROWS,
            )?,
            breakdown: match args.by {
                None => HoldingsBreakdown::Omit,
                Some(HoldingsBy::Connection) => HoldingsBreakdown::Connection,
            },
        })?);
    }
    match super::output_file::destination(&args.output)? {
        Some(Destination::Csv(output)) => {
            let records = csv::records(&receipts);
            return super::output_file::csv(
                &read,
                output,
                "clams.holdings-csv.v1",
                json_output,
                |writer| clams_engine::report_file::write_csv_records(writer, records),
            );
        }
        Some(Destination::Pdf { path, paper }) => {
            return super::output_file::pdf(
                &read,
                path,
                paper,
                "clams.holdings-pdf.v1",
                json_output,
                human::TITLE,
                pdf::sections(&receipts),
            );
        }
        None => {}
    }
    let document = || json!({"schema": "clams.holdings.v1", "networks": receipts.iter().map(json::receipt).collect::<Vec<_>>()});
    if json_output {
        bounded_render(&document())
    } else if crate::presentation::plain() {
        Ok(crate::presentation::plain_record(&document()))
    } else {
        human::receipts(&receipts)
    }
}
