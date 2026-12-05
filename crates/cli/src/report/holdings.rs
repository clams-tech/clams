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
use super::{
    bounded::bounded_render, journal_entries::parse_bound, lots::report_networks,
    pagination::PageWindow,
};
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
                document::sections(&receipts, &labels, args.btc_unit, false),
            );
        }
        None => {}
    }
    display_report(&receipts, &labels, args, json_output)
}

fn display_report(
    receipts: &[clams_engine::HoldingsReceipt],
    labels: &std::collections::BTreeMap<clams_ledger::ConnectionId, String>,
    args: &HoldingsArgs,
    json_output: bool,
) -> CliResult<String> {
    let (generation, root_revision) = receipts.first().map_or((0, 0), |receipt| {
        (receipt.generation.generation.0, receipt.root_revision.0)
    });
    let window = PageWindow::decode(
        "holdings",
        generation,
        root_revision,
        args.limit,
        None,
        args.cursor.as_deref(),
    )?;
    let max_rows = receipts
        .iter()
        .map(|receipt| receipt.report.rows().len())
        .max()
        .unwrap_or(0);
    let next = if args.summary_only {
        None
    } else {
        window.next_cursor("holdings", generation, root_revision, max_rows)?
    };
    let next_command = receipts.iter().find_map(|receipt| {
        (!matches!(
            receipt.market_rate,
            clams_engine::rates::RateLookup::Found(_)
        ))
        .then(|| crate::rates::sync_command(&receipt.fiat))
    });
    let json_document = || {
        json!({
            "schema": "clams.holdings.v1",
            "networks": receipts
                .iter()
                .map(|receipt| json::receipt(receipt, labels, args.summary_only, window))
                .collect::<Vec<_>>(),
            "next": next,
            "next_command": next_command,
        })
    };
    if json_output {
        bounded_render(&json_document())
    } else if crate::presentation::plain() {
        Ok(crate::presentation::plain_record(&json_document()))
    } else {
        let mut text = super::document::text(
            document::TITLE,
            document::sections(receipts, labels, args.btc_unit, args.summary_only),
        )?;
        if let Some(cursor) = next.as_deref() {
            crate::presentation::push_continuation(&mut text, cursor);
        }
        Ok(text)
    }
}
