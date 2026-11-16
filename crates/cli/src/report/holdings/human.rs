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
    writeln!(output, "Bitcoin holdings")?;
    for receipt in receipts {
        let report = &receipt.report;
        let fiat = receipt.fiat.as_str();
        let coverage = input_coverage_name(report.context().coverage.input());
        writeln!(output, "\nNetwork: {}", receipt.network)?;
        writeln!(
            output,
            "Cutoff: {} (inclusive)",
            report.context().as_of.to_rfc3339()
        )?;
        writeln!(
            output,
            "History status: {}; source coverage: {coverage}",
            report.history_status().as_str()
        )?;
        for issue in report.context().coverage.issues() {
            writeln!(output, "{}", issue.detail())?;
        }
        writeln!(
            output,
            "Lot method: {}; history gaps: {}",
            report.policy().as_str(),
            receipt.history_gaps
        )?;
        writeln!(output, "Quantity: {} sat", report.totals().quantity())?;
        writeln!(
            output,
            "In custody: {} sat; in transit: {} sat",
            report.totals().custody_quantity(),
            report.totals().in_transit_quantity()
        )?;
        writeln!(
            output,
            "Known cost basis: {} {fiat}",
            report.totals().known_basis()
        )?;
        writeln!(
            output,
            "Quantity with unknown cost basis: {} sat",
            report.totals().unknown_basis_quantity()
        )?;
        write_price(output, &receipt.market_rate, fiat)?;
        writeln!(
            output,
            "Market value: {}",
            value_text(report.totals().total_value(), fiat)
        )?;
        writeln!(
            output,
            "Value with unknown cost basis: {}",
            value_text(report.totals().unknown_basis_value(), fiat)
        )?;
        writeln!(
            output,
            "Known unrealized gain: {}",
            gain_text(report.totals().known_gain(), fiat)
        )?;
        for connection in &receipt.connections {
            writeln!(
                output,
                "Connection custody: {} sat in {}",
                connection.quantity, connection.connection_id
            )?;
        }
        write_lots(output, receipt)?;
    }
    Ok(())
}

fn write_price(output: &mut BoundedOutput, lookup: &RateLookup, fiat: &str) -> io::Result<()> {
    match lookup {
        RateLookup::Found(rate) => writeln!(
            output,
            "Market price: {} {fiat}/BTC (UTC hour {}; source {}; granularity {})",
            rate.price(),
            rate.at().unix_seconds(),
            rate.source().as_str(),
            rate.granularity().as_str()
        ),
        RateLookup::Stale { age_hours, .. } => writeln!(
            output,
            "Market price: unpriced (cached rate is stale by {age_hours} hours); run rates sync --fiat {fiat}"
        ),
        RateLookup::Missing => writeln!(
            output,
            "Market price: unpriced (no cached rate); run rates sync --fiat {fiat}"
        ),
    }
}

fn write_lots(output: &mut BoundedOutput, receipt: &HoldingsReceipt) -> io::Result<()> {
    let report = &receipt.report;
    let fiat = receipt.fiat.as_str();
    writeln!(output, "Remaining lots: {}", report.rows().len())?;
    writeln!(
        output,
        "Acquired (UTC) | Remaining (sat) | Cost basis | Market value | Unrealized gain"
    )?;
    for row in report.rows() {
        let basis = match row.basis() {
            Basis::Known(amount) => format!("{amount} {fiat}"),
            Basis::Unknown { .. } => "unknown".to_owned(),
        };
        writeln!(
            output,
            "{} | {} | {} | {} | {}",
            row.lot().acquisition().recognized_at().to_rfc3339(),
            row.lot().remaining_quantity(),
            basis,
            value_text(row.value(), fiat),
            gain_text(row.gain(), fiat)
        )?;
    }
    Ok(())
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
