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
    let fiats = super::fiat::parse_or_default(&read, &args.fiat)?;
    let policy_args = args
        .selection
        .rules
        .clone()
        .into_policy_args(args.selection.method, args.tz.clone());
    let policy =
        super::gains_policy::effective(&read.settings()?, args.selection.method, &policy_args)?;
    let networks = report_networks(&read, args.selection.network.as_deref())?;
    let mut by_fiat: Vec<Vec<clams_engine::HoldingsReceipt>> = Vec::with_capacity(fiats.len());
    for fiat in &fiats {
        let mut receipts = Vec::with_capacity(networks.len());
        for network in &networks {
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
            .with_network(Some(network.clone()))
            .with_read_limits(JournalReadLimits::default())
            .with_breakdown(match args.by {
                None => HoldingsBreakdown::Omit,
                Some(HoldingsBy::Connection) => HoldingsBreakdown::Connection,
            });
            receipts.push(read.holdings(&request, cancellation)?);
        }
        by_fiat.push(receipts);
    }
    let primary = by_fiat
        .first()
        .ok_or("at least one fiat currency is required")?;
    let labels = primary
        .iter()
        .flat_map(|receipt| {
            receipt
                .connections
                .iter()
                .map(|custody| custody.connection_id)
                .chain(
                    receipt
                        .history_gap_wallets
                        .iter()
                        .map(|gap| gap.connection_id),
                )
        })
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .map(|id| crate::connection::selector::label(&read, id).map(|label| (id, label)))
        .collect::<CliResult<std::collections::BTreeMap<_, _>>>()?;
    match super::output_file::destination(&args.output)? {
        Some(Destination::Csv(output)) => {
            let records = csv::records(primary);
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
                document::sections(primary, &labels, args.btc_unit, false, None),
            );
        }
        None => {}
    }
    display_report(&by_fiat, &labels, args, json_output)
}

fn display_report(
    by_fiat: &[Vec<clams_engine::HoldingsReceipt>],
    labels: &std::collections::BTreeMap<clams_ledger::ConnectionId, String>,
    args: &HoldingsArgs,
    json_output: bool,
) -> CliResult<String> {
    let receipts = by_fiat
        .first()
        .ok_or("at least one fiat currency is required")?;
    let (generation, root_revision) = receipts.first().map_or((0, 0), |receipt| {
        (receipt.generation.generation.0, receipt.root_revision.0)
    });
    let include_lots = args.lots || args.limit.is_some() || args.cursor.is_some();
    let summary_only = !include_lots;
    let window = PageWindow::decode(
        "holdings",
        generation,
        root_revision,
        args.limit,
        include_lots.then_some(super::pagination::DEFAULT_ROWS_LIMIT),
        args.cursor.as_deref(),
    )?;
    let max_rows = receipts
        .iter()
        .map(|receipt| receipt.report.rows().len())
        .max()
        .unwrap_or(0);
    let next = if summary_only {
        None
    } else {
        window.next_cursor("holdings", generation, root_revision, max_rows)?
    };
    let next_command = by_fiat.iter().flatten().find_map(|receipt| {
        (!matches!(
            receipt.market_rate,
            clams_engine::rates::RateLookup::Found(_)
        ))
        .then(|| crate::rates::sync_command(&receipt.fiat))
    });
    let json_document = || {
        let mut map = serde_json::Map::from_iter([
            ("schema".to_owned(), json!("clams.holdings.v1")),
            (
                "networks".to_owned(),
                json!(
                    receipts
                        .iter()
                        .map(|receipt| json::receipt(receipt, labels, summary_only, window))
                        .collect::<Vec<_>>()
                ),
            ),
            ("next".to_owned(), json!(next)),
            ("next_command".to_owned(), json!(next_command)),
        ]);
        if by_fiat.len() > 1 {
            let currencies = by_fiat
                .iter()
                .map(|set| {
                    let fiat = set.first().map_or("", |item| item.fiat.as_str());
                    json!({
                        "fiat": fiat,
                        "networks": set
                            .iter()
                            .map(|receipt| json::receipt(receipt, labels, summary_only, window))
                            .collect::<Vec<_>>(),
                    })
                })
                .collect::<Vec<_>>();
            map.insert("currencies".to_owned(), json!(currencies));
        }
        serde_json::Value::Object(map)
    };
    if json_output {
        bounded_render(&json_document())
    } else if crate::presentation::plain() {
        Ok(crate::presentation::plain_record(&json_document()))
    } else {
        let mut sections = Vec::new();
        for set in by_fiat {
            sections.extend(document::sections(
                set,
                labels,
                args.btc_unit,
                summary_only,
                Some(window),
            ));
        }
        let mut text = super::document::text(document::TITLE, sections)?;
        if let Some(cursor) = next.as_deref() {
            crate::presentation::push_continuation(&mut text, cursor);
        }
        Ok(text)
    }
}
