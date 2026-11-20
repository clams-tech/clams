#![doc = "Portfolio tables with exact selected amounts, basis gaps and market price status."]

use std::io::{self, Write as _};

use clams_engine::{PortfolioHistoryReceipt, PortfolioHistoryRequest};
use clams_reports::portfolio_history::{PortfolioPrice, PortfolioSample};

use super::selection;
use crate::{
    args::report::PortfolioHistoryArgs,
    report::bounded::{BoundedOutput, MAX_CLI_OUTPUT_BYTES},
    storage::CliResult,
    table,
};

pub(super) fn render(
    receipts: &[PortfolioHistoryReceipt],
    request: &PortfolioHistoryRequest,
    args: &PortfolioHistoryArgs,
) -> CliResult<String> {
    let mut output = BoundedOutput::new(MAX_CLI_OUTPUT_BYTES);
    let written = write(&mut output, receipts, request, args);
    let text = output.finish().map_err(crate::failure::context(
        "portfolio history output is too large; reduce the range or use a coarser interval",
    ))?;
    written?;
    Ok(text.trim_end().to_owned())
}

fn write(
    output: &mut BoundedOutput,
    receipts: &[PortfolioHistoryReceipt],
    request: &PortfolioHistoryRequest,
    args: &PortfolioHistoryArgs,
) -> io::Result<()> {
    writeln!(
        output,
        "Bitcoin portfolio history; metric {}",
        selection::metric_name(args.metric)
    )?;
    writeln!(
        output,
        "Range: {} through {} (inclusive); interval {}; timezone {}",
        request.from.to_rfc3339(),
        request.to.to_rfc3339(),
        request.interval.as_str(),
        request.timezone
    )?;
    for receipt in receipts {
        writeln!(
            output,
            "Network: {}; fiat: {}; lot method: {}; source coverage: {}",
            receipt.network,
            receipt.fiat.as_str(),
            receipt.method.as_str(),
            receipt.generation.coverage.as_str()
        )?;
        if let Some(command) = selection::rate_hint(receipt) {
            writeln!(output, "Some samples lack a usable price. Run {command}")?;
        }
        let rows = receipt
            .report
            .samples
            .iter()
            .map(|sample| row(sample, receipt, args))
            .collect::<Vec<_>>();
        writeln!(output, "{}", table::render(&ROW_HEADINGS, &rows))?;
    }
    Ok(())
}

#[doc = "Column headings of one network's samples."]
pub(super) const ROW_HEADINGS: [&str; 6] = [
    "Cutoff (UTC)",
    "Status",
    "Selected amount",
    "Known basis subtotal",
    "Unknown basis (sat)",
    "Market price",
];

#[doc = "The cells of one sample, under [`ROW_HEADINGS`]."]
pub(super) fn row(
    sample: &PortfolioSample,
    receipt: &PortfolioHistoryReceipt,
    args: &PortfolioHistoryArgs,
) -> Vec<String> {
    let unit = selection::unit(args.metric, &receipt.fiat);
    vec![
        sample.as_of.to_rfc3339(),
        sample.status().as_str().to_owned(),
        selection::amount(sample, args.metric).map_or_else(
            || "unavailable".to_owned(),
            |amount| format!("{amount} {unit}"),
        ),
        format!("{} {}", sample.totals.known_basis, receipt.fiat.as_str()),
        sample.totals.unknown_basis_quantity.to_string(),
        price_text(&sample.price, receipt.fiat.as_str()),
    ]
}

fn price_text(price: &PortfolioPrice, fiat: &str) -> String {
    match price {
        PortfolioPrice::Found { per_btc, .. } => format!("found {per_btc} {fiat}/BTC"),
        PortfolioPrice::Stale {
            per_btc, age_hours, ..
        } => format!("stale {per_btc} {fiat}/BTC ({age_hours}h; unpriced)"),
        PortfolioPrice::Missing => "missing (unpriced)".to_owned(),
    }
}
