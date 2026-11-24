#![doc = "The portfolio history document, shown on the terminal and drawn as a PDF: the calendar and metric, then each network's fiat, lot method, coverage and samples."]

use clams_engine::{PortfolioHistoryReceipt, PortfolioHistoryRequest};
use clams_reports::{
    document::{Block, Section},
    portfolio_history::{PortfolioPrice, PortfolioSample},
};

use super::selection;
use crate::display::{amount, zoned};
use crate::{
    args::report::PortfolioHistoryArgs,
    report::document::{fields, section, table},
};
use clams_ledger::Zone;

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
        let rows = receipt
            .report
            .samples
            .iter()
            .map(|sample| row(sample, receipt, args, request.timezone))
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
        blocks.push(table(&ROW_HEADINGS, rows));
        section(format!("Network: {}", receipt.network), blocks)
    }));
    sections
}

#[doc = "Column headings of one network's samples."]
const ROW_HEADINGS: [&str; 6] = [
    "Cutoff (inclusive)",
    "Status",
    "Selected amount",
    "Known basis",
    "Unknown basis (sat)",
    "Market price (per BTC)",
];

#[doc = "The cells of one sample, under [`ROW_HEADINGS`]."]
fn row(
    sample: &PortfolioSample,
    receipt: &PortfolioHistoryReceipt,
    args: &PortfolioHistoryArgs,
    zone: Zone,
) -> Vec<String> {
    let unit = selection::unit(args.metric, &receipt.fiat);
    vec![
        zoned(sample.as_of, zone),
        sample.status().as_str().to_owned(),
        selection::amount(sample, args.metric).map_or_else(
            || "unavailable".to_owned(),
            |value| format!("{} {unit}", amount(value)),
        ),
        format!(
            "{} {}",
            amount(sample.totals.known_basis),
            receipt.fiat.as_str()
        ),
        amount(sample.totals.unknown_basis_quantity),
        price_text(&sample.price, receipt.fiat.as_str()),
    ]
}

fn price_text(price: &PortfolioPrice, fiat: &str) -> String {
    match price {
        PortfolioPrice::Found { per_btc, .. } => format!("{} {fiat}", amount(*per_btc)),
        PortfolioPrice::Stale {
            per_btc, age_hours, ..
        } => format!("unpriced: {} {fiat} is {age_hours} h old", amount(*per_btc)),
        PortfolioPrice::Missing => "unpriced: no rate".to_owned(),
    }
}
