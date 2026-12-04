#![doc = "Runs read-only Bitcoin holdings reports with automatic assets, cutoff and cached pricing."]

mod csv;
mod document;
mod json;

use clams_engine::{
    CancellationToken, HoldingsBreakdown, HoldingsRequest, api::journal::JournalReadLimits,
};
use clams_reports::holdings::HoldingsLimits;
use serde_json::json;

use super::output_file::Destination;
use super::{bounded::bounded_render, journal_entries::parse_bound, lots::report_networks};
use crate::{
    args::report::{HoldingsArgs, HoldingsBy},
    storage::CliResult,
};

const MAX_OUTPUT_ROWS: usize = 100_000;

pub(super) fn run(
    args: &HoldingsArgs,
    json_output: bool,
    cancellation: &CancellationToken,
) -> CliResult<String> {
    let as_of = parse_bound("--as-of", args.as_of.as_deref())?
        .unwrap_or_else(crate::display::now_timestamp);
    let engine = crate::book::open()?;
    let read = engine.read()?;
    let fiat = crate::setup::reporting_fiat(&read, args.fiat.as_deref())?;
    let policy_args = args
        .selection
        .rules
        .clone()
        .into_policy_args(args.selection.method, args.tz.clone());
    let policy =
        super::gains_policy::effective(&read.settings()?, args.selection.method, &policy_args)?;
    let networks = report_networks(&read, args.selection.network.as_deref())?;
    let mut receipts = Vec::with_capacity(networks.len());
    for network in networks {
        let request = HoldingsRequest::new(
            fiat.clone(),
            policy.clone(),
            as_of,
            HoldingsLimits::try_new(
                MAX_OUTPUT_ROWS,
                MAX_OUTPUT_ROWS,
                MAX_OUTPUT_ROWS,
                MAX_OUTPUT_ROWS,
            )?,
        )
        .with_network(Some(network))
        .with_read_limits(JournalReadLimits::default())
        .with_breakdown(match args.by {
            None => HoldingsBreakdown::Omit,
            Some(HoldingsBy::Connection) => HoldingsBreakdown::Connection,
        });
        receipts.push(read.holdings(&request, cancellation)?);
    }
    let labels = receipts
        .iter()
        .flat_map(|receipt| &receipt.connections)
        .map(|custody| {
            crate::connection::selector::label(&read, custody.connection_id)
                .map(|label| (custody.connection_id, label))
        })
        .collect::<CliResult<std::collections::BTreeMap<_, _>>>()?;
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
                document::TITLE,
                document::sections(&receipts, &labels, args.btc_unit),
            );
        }
        None => {}
    }
    let json_document = || json!({"schema": "clams.holdings.v1", "networks": receipts.iter().map(json::receipt).collect::<Vec<_>>()});
    if json_output {
        bounded_render(&json_document())
    } else if crate::presentation::plain() {
        Ok(crate::presentation::plain_record(&json_document()))
    } else {
        super::document::text(
            document::TITLE,
            document::sections(&receipts, &labels, args.btc_unit),
        )
    }
}
