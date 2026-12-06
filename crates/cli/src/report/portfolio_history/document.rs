#![doc = "The portfolio history document, shown on the terminal and drawn as a PDF: the calendar and metric, then each network's fiat, lot method, coverage and samples."]

use clams_engine::{PortfolioHistoryReceipt, PortfolioHistoryRequest};
use clams_ledger::Zone;
use clams_reports::{
    document::{Block, Section},
    portfolio_history::{PortfolioPrice, PortfolioSample},
};

use super::selection;
use crate::{
    args::report::{BtcDisplayUnit, PortfolioHistoryArgs, PortfolioMetric},
    display::{amount, btc_unit_label, has_sub_satoshi, sat_amount, zoned},
    report::document::{fields, push_fractional_sat_note, section, table},
};

#[doc = "The document title of portfolio history."]
pub(super) const TITLE: &str = "Bitcoin portfolio history";

#[doc = "The sections of portfolio history."]
pub(super) fn sections(
    receipts: &[PortfolioHistoryReceipt],
    request: &PortfolioHistoryRequest,
    args: &PortfolioHistoryArgs,
) -> Vec<Section> {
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
    sections.extend(receipts.iter().map(|receipt| {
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
                receipt.generation.coverage.as_str().to_owned(),
            ),
        ])];
        blocks.extend(selection::rate_hint(receipt).map(|command| {
            Block::Paragraph(format!("Some samples lack a usable price. Run {command}"))
        }));
        if let Some(summary) = summary_fields(receipt, args, request.timezone) {
            blocks.push(Block::Heading("Summary".to_owned()));
            blocks.push(fields(summary));
        }
        blocks.push(table(&heading_refs, rows));
        let has_fraction = receipt.report.samples.iter().any(|sample| {
            has_sub_satoshi(sample.totals.quantity)
                || has_sub_satoshi(sample.totals.unknown_basis_quantity)
        });
        push_fractional_sat_note(&mut blocks, args.btc_unit, has_fraction);
        section(format!("Network: {}", receipt.network), blocks)
    }));
    sections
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
