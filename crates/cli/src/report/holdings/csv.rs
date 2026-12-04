#![doc = "CSV records of remaining holdings lots, per-connection custody and network totals with exact, explicitly blank unknowns."]

use clams_engine::{HoldingsReceipt, rates::RateLookup};
use clams_ledger::Amount;
use clams_lots::Basis;
use clams_reports::holdings::{HoldingGain, HoldingRow};

use crate::report::lots::json::input_coverage_name;

const HEADER: [&str; 19] = [
    "record_type",
    "network",
    "fiat",
    "cutoff_utc",
    "status",
    "coverage",
    "selection_policy",
    "market_rate_status",
    "market_price",
    "acquisition_event_id",
    "acquired_at_utc",
    "custody_id",
    "connection_id",
    "quantity_sats",
    "cost_basis",
    "unknown_basis_evidence",
    "unknown_basis_quantity_sats",
    "market_value",
    "unrealized_gain",
];

#[doc = "One header, then each network's lot records followed by its total record."]
pub(super) fn records(receipts: &[HoldingsReceipt]) -> Vec<Vec<String>> {
    let mut records = vec![HEADER.map(str::to_owned).to_vec()];
    for receipt in receipts {
        for row in receipt.report.rows() {
            records.push(lot(receipt, row));
        }
        for connection in &receipt.connections {
            let mut record = shared(receipt, "connection");
            record.extend([String::new(), String::new(), String::new()]);
            record.push(connection.connection_id.to_string());
            record.push(connection.quantity.to_string());
            record.extend(std::iter::repeat_n(String::new(), 5));
            records.push(record);
        }
        records.push(total(receipt));
    }
    records
}

fn shared(receipt: &HoldingsReceipt, record_type: &str) -> Vec<String> {
    let report = &receipt.report;
    let context = report.context();
    let (rate_status, price) = match &receipt.market_rate {
        RateLookup::Found(rate) => ("found", rate.price().to_string()),
        RateLookup::Stale { rate, .. } => ("stale", rate.price().to_string()),
        RateLookup::Missing => ("missing", String::new()),
        _ => ("unknown", String::new()),
    };
    vec![
        record_type.to_owned(),
        receipt.network.clone(),
        receipt.fiat.as_str().to_owned(),
        context.as_of.to_rfc3339(),
        report.history_status().as_str().to_owned(),
        input_coverage_name(context.coverage.input()).to_owned(),
        report.policy().as_str().to_owned(),
        rate_status.to_owned(),
        price,
    ]
}

fn lot(receipt: &HoldingsReceipt, row: &HoldingRow) -> Vec<String> {
    let acquisition = row.lot().acquisition();
    let (basis, evidence) = basis_columns(row.basis());
    let mut record = shared(receipt, "lot");
    record.extend([
        acquisition.key().id().as_str().to_owned(),
        acquisition.recognized_at().to_rfc3339(),
        acquisition.custody_id().as_str().to_owned(),
        String::new(),
        row.lot().remaining_quantity().to_string(),
        basis,
        evidence,
        String::new(),
        optional(row.value()),
        gain(row.gain()),
    ]);
    record
}

fn total(receipt: &HoldingsReceipt) -> Vec<String> {
    let totals = receipt.report.totals();
    let mut record = shared(receipt, "total");
    record.extend([
        String::new(),
        String::new(),
        String::new(),
        String::new(),
        totals.quantity().to_string(),
        totals.known_basis().to_string(),
        String::new(),
        totals.unknown_basis_quantity().to_string(),
        optional(totals.total_value()),
        gain(totals.known_gain()),
    ]);
    record
}

fn basis_columns(basis: &Basis) -> (String, String) {
    match basis {
        Basis::Known(amount) => (amount.to_string(), String::new()),
        Basis::Unknown { reference } => (String::new(), reference.as_str().to_owned()),
    }
}

fn optional(amount: Option<Amount>) -> String {
    amount.map_or_else(String::new, |amount| amount.to_string())
}

fn gain(gain: Option<HoldingGain>) -> String {
    match gain {
        Some(HoldingGain::Gain(amount)) => amount.to_string(),
        Some(HoldingGain::Loss(amount)) => format!("-{amount}"),
        None | Some(_) => String::new(),
    }
}
