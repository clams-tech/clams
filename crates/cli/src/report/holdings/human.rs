#![doc = "Presents typed holdings quantities, basis, cached pricing and remaining acquisition lots."]

use std::io::{self, Write as _};

use clams_engine::{HoldingsReceipt, rates::RateLookup};
use clams_ledger::Amount;
use clams_lots::Basis;
use clams_reports::holdings::HoldingGain;

use crate::{
    report::bounded::{BoundedOutput, MAX_CLI_OUTPUT_BYTES},
    report::lots::json::input_coverage_name,
    storage::CliResult,
};

pub(super) fn receipts(receipts: &[HoldingsReceipt]) -> CliResult<String> {
    let mut output = BoundedOutput::new(MAX_CLI_OUTPUT_BYTES);
    let rendered = write_receipts(&mut output, receipts);
    let text = output.finish()?;
    rendered?;
    Ok(text.trim_end().to_owned())
}

fn write_receipts(output: &mut BoundedOutput, receipts: &[HoldingsReceipt]) -> io::Result<()> {
    writeln!(output, "{TITLE}")?;
    for receipt in receipts {
        writeln!(output, "\nNetwork: {}", receipt.network)?;
        for (label, value) in status_fields(receipt) {
            writeln!(output, "{label}: {value}")?;
        }
        for issue in receipt.report.context().coverage.issues() {
            writeln!(output, "{}", issue.detail())?;
        }
        for (label, value) in total_fields(receipt) {
            writeln!(output, "{label}: {value}")?;
        }
        writeln!(output, "Remaining lots: {}", receipt.report.rows().len())?;
        writeln!(output, "{}", LOT_HEADINGS.join(" | "))?;
        for row in lot_rows(receipt) {
            writeln!(output, "{}", row.join(" | "))?;
        }
    }
    Ok(())
}

#[doc = "The title of the holdings report."]
pub(super) const TITLE: &str = "Bitcoin holdings";

#[doc = "Column headings of the remaining lots."]
pub(super) const LOT_HEADINGS: [&str; 5] = [
    "Acquired (UTC)",
    "Remaining (sat)",
    "Cost basis",
    "Market value",
    "Unrealized gain",
];

#[doc = "The cutoff and history status of one network."]
pub(super) fn status_fields(receipt: &HoldingsReceipt) -> Vec<(&'static str, String)> {
    let report = &receipt.report;
    let coverage = input_coverage_name(report.context().coverage.input());
    vec![
        (
            "Cutoff",
            format!("{} (inclusive)", report.context().as_of.to_rfc3339()),
        ),
        (
            "History status",
            format!(
                "{}; source coverage: {coverage}",
                report.history_status().as_str()
            ),
        ),
    ]
}

#[doc = "The lot method, totals, market price and per-connection custody of one network."]
pub(super) fn total_fields(receipt: &HoldingsReceipt) -> Vec<(&'static str, String)> {
    let report = &receipt.report;
    let totals = report.totals();
    let fiat = receipt.fiat.as_str();
    let mut fields = vec![
        (
            "Lot method",
            format!(
                "{}; history gaps: {}",
                report.policy().as_str(),
                receipt.history_gaps
            ),
        ),
        ("Quantity", format!("{} sat", totals.quantity())),
        (
            "In custody",
            format!(
                "{} sat; in transit: {} sat",
                totals.custody_quantity(),
                totals.in_transit_quantity()
            ),
        ),
        (
            "Known cost basis",
            format!("{} {fiat}", totals.known_basis()),
        ),
        (
            "Quantity with unknown cost basis",
            format!("{} sat", totals.unknown_basis_quantity()),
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
    ];
    fields.extend(receipt.connections.iter().map(|connection| {
        (
            "Connection custody",
            format!(
                "{} sat in {}",
                connection.quantity, connection.connection_id
            ),
        )
    }));
    fields
}

fn price_text(lookup: &RateLookup, fiat: &clams_rates::FiatCode) -> String {
    match lookup {
        RateLookup::Found(rate) => format!(
            "{} {}/BTC (UTC hour {}; source {}; granularity {})",
            rate.price(),
            fiat.as_str(),
            rate.at().unix_seconds(),
            rate.source().as_str(),
            rate.granularity().as_str()
        ),
        RateLookup::Stale { age_hours, .. } => format!(
            "unpriced (cached rate is stale by {age_hours} hours); run {}",
            crate::rates::sync_command(fiat)
        ),
        RateLookup::Missing => {
            format!(
                "unpriced (no cached rate); run {}",
                crate::rates::sync_command(fiat)
            )
        }
    }
}

#[doc = "One row of cells per remaining lot, under [`LOT_HEADINGS`]."]
pub(super) fn lot_rows(receipt: &HoldingsReceipt) -> Vec<Vec<String>> {
    let fiat = receipt.fiat.as_str();
    receipt
        .report
        .rows()
        .iter()
        .map(|row| {
            let basis = match row.basis() {
                Basis::Known(amount) => format!("{amount} {fiat}"),
                Basis::Unknown { .. } => "unknown".to_owned(),
            };
            vec![
                row.lot().acquisition().recognized_at().to_rfc3339(),
                row.lot().remaining_quantity().to_string(),
                basis,
                value_text(row.value(), fiat),
                gain_text(row.gain(), fiat),
            ]
        })
        .collect()
}

fn value_text(value: Option<Amount>, fiat: &str) -> String {
    value.map_or_else(
        || "unpriced".to_owned(),
        |amount| format!("{amount} {fiat}"),
    )
}

fn gain_text(gain: Option<HoldingGain>, fiat: &str) -> String {
    match gain {
        Some(HoldingGain::Gain(amount)) => format!("gain {amount} {fiat}"),
        Some(HoldingGain::Loss(amount)) => format!("loss {amount} {fiat}"),
        None => "unknown".to_owned(),
    }
}
