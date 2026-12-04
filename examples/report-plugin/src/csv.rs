#![doc = r" Writes every realized-gains row of a report as one CSV line, as Clams computed it."]

use crate::bindings::exports::clams::report::report::{
    Amount, GainRow, Leg, MatchedBy, ReportInput, Settlement,
};

#[doc = r" The CSV header; every line has one cell per column."]
const HEADER: [&str; 17] = [
    "network",
    "disposal_id",
    "disposed_date",
    "leg",
    "asset",
    "quantity",
    "acquisition_id",
    "acquired_date",
    "holding_period",
    "matched_by",
    "designated_at",
    "proceeds",
    "cost_basis",
    "gain",
    "status",
    "settlement",
    "connections",
];

#[doc = r" The CSV text of `input`: the header, then each network's rows in the order Clams gave them."]
#[doc = r" An unknown amount, a pooled row's acquisition and holding period, and a missing designation"]
#[doc = r" time are empty cells; the `status` column says why a row is incomplete."]
pub(crate) fn render(input: &ReportInput) -> String {
    let mut text = line(HEADER.map(str::to_owned));
    for network in &input.networks {
        for row in &network.rows {
            text.push_str(&line(cells(&network.network, row)));
        }
    }
    text
}

#[doc = r" One row's cells, in [`HEADER`] order."]
fn cells(network: &str, row: &GainRow) -> [String; 17] {
    let acquisition = row.acquisition.as_ref();
    [
        network.to_owned(),
        row.disposal_id.clone(),
        row.disposed_date.clone(),
        match row.leg {
            Leg::Principal => "principal",
            Leg::Fee => "fee",
        }
        .to_owned(),
        row.asset.clone(),
        row.quantity.clone(),
        acquisition.map_or_else(String::new, |lot| lot.id.clone()),
        acquisition.map_or_else(String::new, |lot| lot.acquired_date.clone()),
        row.term.clone().unwrap_or_default(),
        match &row.matched_by {
            MatchedBy::Method => "method".to_owned(),
            MatchedBy::Designation => "designation".to_owned(),
            MatchedBy::Rule(rule) => rule.clone(),
            MatchedBy::Pool => "pool".to_owned(),
        },
        row.designated_at
            .map_or_else(String::new, |at| at.to_string()),
        amount(&row.proceeds),
        amount(&row.cost_basis),
        amount(&row.gain),
        row.status.clone(),
        match row.settlement {
            Settlement::Final => "final",
            Settlement::Provisional => "provisional",
        }
        .to_owned(),
        row.connections
            .iter()
            .map(|connection| connection.label.as_str())
            .collect::<Vec<_>>()
            .join("; "),
    ]
}

#[doc = r" A known amount's decimal text, or an empty cell for an unknown one."]
fn amount(amount: &Amount) -> String {
    match amount {
        Amount::Known(value) => value.clone(),
        Amount::Unknown => String::new(),
    }
}

#[doc = r" One CSV line ending in CRLF, quoting each cell that holds a comma, a quote or a line break."]
fn line(cells: [String; 17]) -> String {
    let quoted: Vec<String> = cells
        .into_iter()
        .map(|cell| {
            if cell.contains([',', '"', '\r', '\n']) {
                format!("\"{}\"", cell.replace('"', "\"\""))
            } else {
                cell
            }
        })
        .collect();
    format!("{}\r\n", quoted.join(","))
}

#[cfg(test)]
mod tests;
