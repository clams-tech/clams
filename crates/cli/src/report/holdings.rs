#![doc = "Runs read-only Bitcoin holdings reports with automatic assets, cutoff and cached pricing."]

mod csv;
mod document;
mod json;

use clams_engine::{
    CancellationToken, HoldingsBreakdown, HoldingsRequest, api::journal::JournalReadLimits,
};
use clams_reports::holdings::{HoldingsLimits, HoldingsRowSelection};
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

pub(super) fn run(
    args: &HoldingsArgs,
    json_output: bool,
    cancellation: &CancellationToken,
) -> CliResult<String> {
    let as_of = parse_bound("--as-of", args.as_of.as_deref())?
        .unwrap_or_else(crate::display::now_timestamp);
    let destination = super::output_file::destination(&args.output)?;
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
    let include_lots = args.lots || args.limit.is_some() || args.cursor.is_some();
    let generation = read.fresh_generation()?.generation.0;
    let root_revision = read.root_info()?.data_revision.0;
    let window = PageWindow::decode(
        "holdings",
        generation,
        root_revision,
        args.limit,
        include_lots.then_some(super::pagination::DEFAULT_ROWS_LIMIT),
        args.cursor.as_deref(),
    )?;
    let row_selection = match &destination {
        Some(Destination::Csv(_) | Destination::Pdf { .. }) => HoldingsRowSelection::All,
        None if !include_lots => HoldingsRowSelection::SummaryOnly,
        None => HoldingsRowSelection::Page {
            offset: window.offset,
            limit: window.limit.unwrap_or(usize::MAX),
        },
    };
    let mut by_fiat: Vec<Vec<clams_engine::HoldingsReceipt>> = Vec::with_capacity(fiats.len());
    for fiat in &fiats {
        let mut receipts = Vec::with_capacity(networks.len());
        for network in &networks {
            let request = HoldingsRequest::new(
                fiat.clone(),
                policy.clone(),
                as_of,
                HoldingsLimits::unbounded(),
            )
            .with_network(Some(network.clone()))
            .with_read_limits(JournalReadLimits::default())
            .with_row_selection(row_selection)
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
    let labels = connection_labels(&read, primary)?;
    match destination {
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
                document::sections(&read, primary, &labels, args.btc_unit, false)?,
            );
        }
        None => {}
    }
    display_report(
        &read,
        &by_fiat,
        &labels,
        args,
        window,
        include_lots,
        json_output,
    )
}

fn connection_labels(
    read: &clams_engine::EngineRead<'_>,
    receipts: &[clams_engine::HoldingsReceipt],
) -> CliResult<std::collections::BTreeMap<clams_ledger::ConnectionId, String>> {
    receipts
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
        .map(|id| crate::connection::selector::label(read, id).map(|label| (id, label)))
        .collect()
}

fn display_report(
    read: &clams_engine::EngineRead<'_>,
    by_fiat: &[Vec<clams_engine::HoldingsReceipt>],
    labels: &std::collections::BTreeMap<clams_ledger::ConnectionId, String>,
    args: &HoldingsArgs,
    window: PageWindow,
    include_lots: bool,
    json_output: bool,
) -> CliResult<String> {
    let receipts = by_fiat
        .first()
        .ok_or("at least one fiat currency is required")?;
    let (generation, root_revision) = receipts.first().map_or((0, 0), |receipt| {
        (receipt.generation.generation.0, receipt.root_revision.0)
    });
    let summary_only = !include_lots;
    let max_rows = receipts
        .iter()
        .map(|receipt| receipt.report.total_rows())
        .max()
        .unwrap_or(0);
    let next = if summary_only {
        None
    } else {
        window.next_cursor("holdings", generation, root_revision, max_rows)?
    };
    let mut next_command = None;
    for receipt in by_fiat.iter().flatten() {
        let recovery = super::fiat::rate_recovery(
            read,
            &receipt.fiat,
            &receipt.market_rate,
            Some("clams report holdings"),
        )?;
        if let Some(cmd) = recovery.next_command {
            next_command = Some(cmd);
            break;
        }
    }
    let build_json = || -> CliResult<serde_json::Value> {
        let mut primary_networks = Vec::with_capacity(receipts.len());
        for (net_idx, receipt) in receipts.iter().enumerate() {
            let mut val = json::receipt(read, receipt, labels, summary_only)?;
            if by_fiat.len() > 1
                && let Some(obj) = val.as_object_mut()
            {
                let mut currencies = serde_json::Map::new();
                for set in by_fiat {
                    if let Some(fiat_receipt) = set.get(net_idx) {
                        currencies.insert(
                            fiat_receipt.fiat.as_str().to_owned(),
                            json::receipt(read, fiat_receipt, labels, summary_only)?,
                        );
                    }
                }
                obj.insert(
                    "currencies".to_owned(),
                    serde_json::Value::Object(currencies),
                );
            }
            primary_networks.push(val);
        }
        let consolidated = args
            .consolidate
            .then(|| super::consolidate::summarize_network_entries(&primary_networks));
        let mut map = serde_json::Map::from_iter([
            ("schema".to_owned(), json!("clams.holdings.v1")),
            ("networks".to_owned(), json!(primary_networks)),
            ("next".to_owned(), json!(next)),
            ("next_command".to_owned(), json!(next_command)),
        ]);
        if let Some(tiers) = consolidated {
            map.insert("consolidated".to_owned(), serde_json::Value::Array(tiers));
        }
        Ok(serde_json::Value::Object(map))
    };
    if json_output {
        bounded_render(&build_json()?)
    } else if crate::presentation::plain() {
        Ok(crate::presentation::plain_record(&build_json()?))
    } else {
        let mut sections = Vec::new();
        for set in by_fiat {
            sections.extend(document::sections(
                read,
                set,
                labels,
                args.btc_unit,
                summary_only,
            )?);
        }
        let mut text = super::document::text(document::TITLE, sections)?;
        if let Some(cursor) = next.as_deref() {
            crate::presentation::push_continuation(&mut text, cursor);
        }
        Ok(text)
    }
}
