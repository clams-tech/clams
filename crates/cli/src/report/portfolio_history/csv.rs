#![doc = "CSV records of portfolio samples with every metric, explicit basis gaps and market price state."]

use clams_engine::PortfolioHistoryReceipt;
use clams_ledger::Amount;
use clams_reports::portfolio_history::{PortfolioPrice, PortfolioSample};

use super::selection;
use crate::report::lots::json::input_coverage_name;

const HEADER: [&str; 14] = [
    "network",
    "fiat",
    "selection_policy",
    "cutoff_utc",
    "status",
    "coverage",
    "quantity_sats",
    "known_basis",
    "unknown_basis_quantity_sats",
    "basis",
    "value",
    "market_rate_status",
    "market_price",
    "market_rate_age_hours",
];

#[doc = "One header, then one record per network sample in cutoff order."]
pub(super) fn records(receipts: &[PortfolioHistoryReceipt]) -> Vec<Vec<String>> {
    let mut records = vec![HEADER.map(str::to_owned).to_vec()];
    for receipt in receipts {
        for sample in &receipt.report.samples {
            records.push(record(receipt, sample));
        }
    }
    records
}

fn record(receipt: &PortfolioHistoryReceipt, sample: &PortfolioSample) -> Vec<String> {
    let (price, age) = match &sample.price {
        PortfolioPrice::Found { per_btc, .. } => (per_btc.to_string(), String::new()),
        PortfolioPrice::Stale {
            per_btc, age_hours, ..
        } => (per_btc.to_string(), age_hours.to_string()),
        PortfolioPrice::Missing | _ => (String::new(), String::new()),
    };
    vec![
        receipt.network.clone(),
        receipt.fiat.as_str().to_owned(),
        receipt.policy.first().order().as_str().to_owned(),
        sample.as_of.to_rfc3339(),
        sample.status().as_str().to_owned(),
        input_coverage_name(sample.coverage.input()).to_owned(),
        sample.totals.quantity.to_string(),
        sample.totals.known_basis.to_string(),
        sample.totals.unknown_basis_quantity.to_string(),
        optional(sample.basis),
        optional(sample.value),
        selection::price_name(&sample.price).to_owned(),
        price,
        age,
    ]
}

fn optional(amount: Option<Amount>) -> String {
    amount.map_or_else(String::new, |amount| amount.to_string())
}
