#![doc = "The portfolio history document, shown on the terminal and drawn as a PDF: the calendar and metric, then each network's fiat, lot method, coverage and samples."]

use std::collections::BTreeMap;

use clams_engine::{PortfolioHistoryReceipt, PortfolioHistoryRequest};
use clams_ledger::{ConnectionId, Zone};
use clams_reports::{
    document::{Block, Section},
    portfolio_history::{PortfolioPrice, PortfolioSample},
};

use super::{CurrencySeries, breakdown::BreakdownMap, selection};
use crate::{
    args::report::{BtcDisplayUnit, PortfolioBy, PortfolioHistoryArgs, PortfolioMetric},
    display::{amount, btc_unit_label, decimal_text, has_sub_satoshi, sat_amount, zoned},
    report::document::{fields, push_fractional_sat_note, section, table},
    storage::CliResult,
};

#[doc = "The document title of portfolio history."]
pub(super) const TITLE: &str = "Bitcoin portfolio history";

#[doc = "The sections of portfolio history."]
pub(super) fn sections(
    series: &[CurrencySeries],
    request: &PortfolioHistoryRequest,
    args: &PortfolioHistoryArgs,
    breakdowns: Option<&BreakdownMap>,
    labels: &BTreeMap<ConnectionId, String>,
) -> CliResult<Vec<Section>> {
    let mut sections = vec![section(
        "Calendar",
        vec![fields([
            ("Metric", selection::metric_name(args.metric).to_owned()),
            ("From (inclusive)", zoned(request.from, request.timezone)),
            ("To (inclusive)", zoned(request.to, request.timezone)),
            ("Interval", request.interval.as_str().to_owned()),
            ("Timezone", request.timezone.to_string()),
        ])],
    )];
    let multi_fiat = series.len() > 1;
    for entry in series {
        for receipt in &entry.receipts {
            sections.push(network_section(
                receipt, request, args, breakdowns, labels, multi_fiat,
            )?);
        }
    }
    Ok(sections)
}

fn network_section(
    receipt: &PortfolioHistoryReceipt,
    request: &PortfolioHistoryRequest,
    args: &PortfolioHistoryArgs,
    breakdowns: Option<&BreakdownMap>,
    labels: &BTreeMap<ConnectionId, String>,
    multi_fiat: bool,
) -> CliResult<Section> {
    let show_unknown_basis = receipt
        .report
        .samples
        .iter()
        .any(|sample| !sample.totals.unknown_basis_quantity.value().is_zero());
    let headings = row_headings(receipt, args, show_unknown_basis);
    let heading_refs = headings.iter().map(String::as_str).collect::<Vec<_>>();
    let rows = receipt
        .report
        .samples
        .iter()
        .map(|sample| row(sample, args, request.timezone, show_unknown_basis))
        .collect();
    let mut blocks = vec![fields([
        ("Fiat", receipt.fiat.as_str().to_owned()),
        (
            "Lot method",
            crate::report::gains_policy::schedule_text(&receipt.policy),
        ),
        (
            "Source coverage",
            receipt
                .report
                .samples
                .last()
                .map_or_else(
                    || receipt.generation.coverage.as_str(),
                    |sample| {
                        crate::report::lots::json::input_coverage_name(sample.coverage.input())
                    },
                )
                .to_owned(),
        ),
    ])];
    if receipt.history_gaps > 0 {
        let unit = btc_unit_label(args.btc_unit);
        let gap_qty = sat_amount(receipt.history_gap_quantity, args.btc_unit);
        let wallet_list: Vec<String> = receipt
            .history_gap_wallets
            .iter()
            .map(|wallet| {
                let name = labels
                    .get(&wallet.connection_id)
                    .cloned()
                    .unwrap_or_else(|| wallet.connection_id.to_string());
                format!(
                    "{name}: {} {unit} ({} gap{})",
                    sat_amount(wallet.quantity, args.btc_unit),
                    wallet.gap_count,
                    if wallet.gap_count == 1 { "" } else { "s" }
                )
            })
            .collect();
        let detail = if wallet_list.is_empty() {
            String::new()
        } else {
            format!(" ({})", wallet_list.join(", "))
        };
        blocks.push(Block::Paragraph(format!(
            "History gaps: {} unfunded spend{} totaling {gap_qty} {unit}{detail}. Portfolio quantities reflect tracked acquisition lots and exceed net balance-sheet positions by this gap.",
            receipt.history_gaps,
            if receipt.history_gaps == 1 { "" } else { "s" }
        )));
    }
    blocks.extend(selection::rate_hint(receipt).map(|command| {
        Block::Paragraph(format!("Some samples lack a usable price. Run {command}"))
    }));
    if let Some(summary) = summary_fields(receipt, args, request.timezone) {
        blocks.push(Block::Heading("Summary".to_owned()));
        blocks.push(fields(summary));
    }
    blocks.push(table(&heading_refs, rows));
    if let (Some(by), Some(map)) = (args.by, breakdowns)
        && let Some(block) = breakdown_block(receipt, request.timezone, by, map, args.btc_unit)?
    {
        blocks.push(Block::Heading(format!("Breakdown by {}", by.as_str())));
        blocks.push(block);
    }
    let has_fraction = receipt.report.samples.iter().any(|sample| {
        has_sub_satoshi(sample.totals.quantity)
            || has_sub_satoshi(sample.totals.unknown_basis_quantity)
    });
    push_fractional_sat_note(&mut blocks, args.btc_unit, has_fraction);
    let title = if multi_fiat {
        format!("Network: {} ({})", receipt.network, receipt.fiat.as_str())
    } else {
        format!("Network: {}", receipt.network)
    };
    Ok(section(title, blocks))
}

fn breakdown_block(
    receipt: &PortfolioHistoryReceipt,
    zone: Zone,
    by: PortfolioBy,
    map: &BreakdownMap,
    btc_unit: BtcDisplayUnit,
) -> CliResult<Option<Block>> {
    let fiat_code = receipt.fiat.as_str();
    let mut rows = Vec::new();
    for sample in &receipt.report.samples {
        let Some(items) = map.get(&(receipt.network.clone(), sample.as_of)) else {
            continue;
        };
        for item in items {
            let amt = clams_ledger::Amount::new(item.quantity_sats.abs(), 3)?;
            let rendered = sat_amount(amt, btc_unit);
            let qty_text = if item.quantity_sats.is_sign_negative() && !item.quantity_sats.is_zero()
            {
                format!("-{rendered}")
            } else {
                rendered
            };
            let fiat_text = item
                .fiat_valuations
                .get(fiat_code)
                .and_then(|v| v.get("value").and_then(serde_json::Value::as_str))
                .map_or_else(
                    || "unpriced".to_owned(),
                    |raw| format!("{} {fiat_code}", decimal_text(raw)),
                );
            rows.push(vec![
                zoned(sample.as_of, zone),
                item.label.clone(),
                qty_text,
                fiat_text,
            ]);
        }
    }
    if rows.is_empty() {
        return Ok(None);
    }
    let dim_heading = match by {
        PortfolioBy::Connection => "Connection",
        PortfolioBy::Account => "Account",
    };
    let qty_heading = format!("Quantity ({})", btc_unit_label(btc_unit));
    let fiat_heading = format!("Value ({fiat_code})");
    Ok(Some(table(
        &["Cutoff", dim_heading, &qty_heading, &fiat_heading],
        rows,
    )))
}

fn summary_fields(
    receipt: &PortfolioHistoryReceipt,
    args: &PortfolioHistoryArgs,
    zone: Zone,
) -> Option<Vec<(&'static str, String)>> {
    let samples = &receipt.report.samples;
    if samples.len() <= 1 {
        return None;
    }
    let first = samples.first()?;
    let last = samples.last()?;
    let unit = match args.metric {
        PortfolioMetric::Quantity => btc_unit_label(args.btc_unit),
        PortfolioMetric::Value | PortfolioMetric::Basis => receipt.fiat.as_str(),
    };
    let sample_text = |sample: &PortfolioSample| {
        let value = selection::amount(sample, args.metric).map_or_else(
            || "unavailable".to_owned(),
            |amount| {
                format!(
                    "{} {unit}",
                    format_metric_value(amount, args.metric, args.btc_unit)
                )
            },
        );
        format!("{value} ({})", zoned(sample.as_of, zone))
    };
    Some(vec![
        ("Samples", samples.len().to_string()),
        ("Start", sample_text(first)),
        ("End", sample_text(last)),
    ])
}

fn row_headings(
    receipt: &PortfolioHistoryReceipt,
    args: &PortfolioHistoryArgs,
    show_unknown_basis: bool,
) -> Vec<String> {
    let fiat = receipt.fiat.as_str();
    let btc_label = btc_unit_label(args.btc_unit);
    let metric_heading = match args.metric {
        PortfolioMetric::Value => format!("Market value ({fiat})"),
        PortfolioMetric::Basis => format!("Total basis ({fiat})"),
        PortfolioMetric::Quantity => format!("Quantity ({btc_label})"),
    };
    let mut headings = vec![
        "Cutoff (inclusive)".to_owned(),
        "Status".to_owned(),
        metric_heading,
        format!("Known basis ({fiat})"),
    ];
    if show_unknown_basis {
        headings.push(format!("Unknown basis ({btc_label})"));
    }
    headings.push(format!("Market price ({fiat}/BTC)"));
    headings
}

fn row(
    sample: &PortfolioSample,
    args: &PortfolioHistoryArgs,
    zone: Zone,
    show_unknown_basis: bool,
) -> Vec<String> {
    let selected = selection::amount(sample, args.metric).map_or_else(
        || "unavailable".to_owned(),
        |value| format_metric_value(value, args.metric, args.btc_unit),
    );
    let mut cells = vec![
        zoned(sample.as_of, zone),
        sample.status().as_str().to_owned(),
        selected,
        amount(sample.totals.known_basis),
    ];
    if show_unknown_basis {
        cells.push(sat_amount(
            sample.totals.unknown_basis_quantity,
            args.btc_unit,
        ));
    }
    cells.push(price_text(&sample.price));
    cells
}

fn format_metric_value(
    value: clams_ledger::Amount,
    metric: PortfolioMetric,
    btc_unit: BtcDisplayUnit,
) -> String {
    match metric {
        PortfolioMetric::Quantity => sat_amount(value, btc_unit),
        PortfolioMetric::Value | PortfolioMetric::Basis => amount(value),
    }
}

fn price_text(price: &PortfolioPrice) -> String {
    match price {
        PortfolioPrice::Found { per_btc, .. } => amount(*per_btc),
        PortfolioPrice::Stale {
            per_btc, age_hours, ..
        } => format!("unpriced: {} is {age_hours} h old", amount(*per_btc)),
        PortfolioPrice::Missing | _ => "unpriced: no rate".to_owned(),
    }
}
