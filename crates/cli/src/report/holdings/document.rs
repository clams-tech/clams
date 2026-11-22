#![doc = "The holdings document, shown on the terminal and drawn as a PDF: typed quantities, basis, cached pricing, custody by connection and remaining acquisition lots."]

use std::collections::BTreeMap;

use clams_engine::{HoldingsReceipt, rates::RateLookup};
use clams_ledger::{Amount, ConnectionId, DateTime, Utc};
use clams_lots::Basis;
use clams_reports::{
    document::{Block, Section},
    holdings::HoldingGain,
};

use crate::{
    display::{amount, decimal, negative, utc},
    report::{
        document::{fields, section, table},
        lots::json::input_coverage_name,
    },
};

#[doc = "The title of the holdings report."]
pub(super) const TITLE: &str = "Bitcoin holdings";

#[doc = "One section per network; `labels` names the connections that hold custody."]
pub(super) fn sections(
    receipts: &[HoldingsReceipt],
    labels: &BTreeMap<ConnectionId, String>,
) -> Vec<Section> {
    receipts
        .iter()
        .map(|receipt| {
            let mut blocks = vec![fields(status_fields(receipt))];
            blocks.extend(
                receipt
                    .report
                    .context()
                    .coverage
                    .issues()
                    .iter()
                    .map(|issue| Block::Paragraph(issue.detail().to_owned())),
            );
            blocks.push(fields(total_fields(receipt)));
            if !receipt.connections.is_empty() {
                blocks.push(Block::Heading("Custody by connection".to_owned()));
                blocks.push(table(
                    &["Connection", "Quantity (sat)"],
                    receipt
                        .connections
                        .iter()
                        .map(|custody| {
                            vec![
                                labels
                                    .get(&custody.connection_id)
                                    .cloned()
                                    .unwrap_or_else(|| custody.connection_id.to_string()),
                                amount(custody.quantity),
                            ]
                        })
                        .collect(),
                ));
            }
            blocks.push(Block::Heading(format!(
                "Remaining lots: {}",
                receipt.report.rows().len()
            )));
            if !receipt.report.rows().is_empty() {
                blocks.push(lot_table(receipt));
            }
            section(format!("Network: {}", receipt.network), blocks)
        })
        .collect()
}

#[doc = "The cutoff and history status of one network."]
fn status_fields(receipt: &HoldingsReceipt) -> Vec<(&'static str, String)> {
    let report = &receipt.report;
    vec![
        ("Cutoff (inclusive)", utc(report.context().as_of)),
        (
            "History status",
            report.history_status().as_str().to_owned(),
        ),
        (
            "Source coverage",
            input_coverage_name(report.context().coverage.input()).to_owned(),
        ),
        ("Lot method", report.policy().as_str().to_owned()),
        ("History gaps", receipt.history_gaps.to_string()),
    ]
}

#[doc = "The totals and market price of one network."]
fn total_fields(receipt: &HoldingsReceipt) -> Vec<(&'static str, String)> {
    let totals = receipt.report.totals();
    let fiat = receipt.fiat.as_str();
    vec![
        ("Quantity", format!("{} sat", amount(totals.quantity()))),
        (
            "In custody",
            format!("{} sat", amount(totals.custody_quantity())),
        ),
        (
            "In transit",
            format!("{} sat", amount(totals.in_transit_quantity())),
        ),
        (
            "Unknown cost basis",
            format!("{} sat", amount(totals.unknown_basis_quantity())),
        ),
        (
            "Known cost basis",
            format!("{} {fiat}", amount(totals.known_basis())),
        ),
        (
            "Market price",
            price_text(&receipt.market_rate, &receipt.fiat),
        ),
        ("Market value", value_text(totals.total_value(), fiat)),
        (
            "Value with unknown cost basis",
            value_text(totals.unknown_basis_value(), fiat),
        ),
        (
            "Known unrealized gain",
            gain_text(totals.known_gain(), fiat),
        ),
    ]
}

fn price_text(lookup: &RateLookup, fiat: &clams_rates::FiatCode) -> String {
    match lookup {
        RateLookup::Found(rate) => {
            let seconds = rate.at().unix_seconds();
            let hour = DateTime::<Utc>::from_timestamp(seconds, 0)
                .map_or_else(|| format!("UTC hour {seconds}"), utc);
            format!(
                "{} {}/BTC at {hour} ({}, {})",
                decimal(rate.price()),
                fiat.as_str(),
                rate.source().as_str(),
                rate.granularity().as_str()
            )
        }
        RateLookup::Stale { age_hours, .. } => format!(
            "unpriced: the cached rate is {age_hours} h old; run {}",
            crate::rates::sync_command(fiat)
        ),
        RateLookup::Missing => {
            format!(
                "unpriced: no cached rate; run {}",
                crate::rates::sync_command(fiat)
            )
        }
    }
}

#[doc = "The remaining lots, one row each."]
fn lot_table(receipt: &HoldingsReceipt) -> Block {
    let fiat = receipt.fiat.as_str();
    let rows = receipt
        .report
        .rows()
        .iter()
        .map(|row| {
            let basis = match row.basis() {
                Basis::Known(value) => amount(*value),
                Basis::Unknown { .. } => "unknown".to_owned(),
            };
            vec![
                utc(row.lot().acquisition().recognized_at()),
                amount(row.lot().remaining_quantity()),
                basis,
                row.value().map_or_else(|| "unpriced".to_owned(), amount),
                row.gain().map_or_else(|| "unknown".to_owned(), signed),
            ]
        })
        .collect();
    table(
        &[
            "Acquired",
            "Remaining (sat)",
            &format!("Cost basis ({fiat})"),
            &format!("Market value ({fiat})"),
            &format!("Unrealized gain ({fiat})"),
        ],
        rows,
    )
}

fn value_text(value: Option<Amount>, fiat: &str) -> String {
    value.map_or_else(
        || "unpriced".to_owned(),
        |value| format!("{} {fiat}", amount(value)),
    )
}

fn gain_text(gain: Option<HoldingGain>, fiat: &str) -> String {
    gain.map_or_else(
        || "unknown".to_owned(),
        |gain| format!("{} {fiat}", signed(gain)),
    )
}

fn signed(gain: HoldingGain) -> String {
    match gain {
        HoldingGain::Gain(value) => amount(value),
        HoldingGain::Loss(value) => negative(value),
    }
}
