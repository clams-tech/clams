#![doc = "The realized gains document, shown on the terminal and drawn as a PDF: each network's status, fiat, cost method, period, disposal rows with a known total, and fee and disallowed-loss totals."]

use clams_engine::RealizedGainsReceipt;
use clams_lots::Basis;
use clams_reports::{
    document::{Block, Section},
    realized_gains::{SignedAmount, SignedGain},
};

use super::render::{designation_warnings, incomplete_reasons, leg_name};
use crate::{
    display::{amount, negative, utc},
    report::document::{fields, section, table},
    storage::CliResult,
};

#[doc = "The document title of realized gains."]
pub(super) const TITLE: &str = "Realized gains";

#[doc = "One section per network."]
pub(super) fn sections(receipts: &[RealizedGainsReceipt]) -> CliResult<Vec<Section>> {
    receipts.iter().map(network_section).collect()
}

fn network_section(receipt: &RealizedGainsReceipt) -> CliResult<Section> {
    let range = receipt.report.range();
    let bound = |time: Option<clams_ledger::DateTime<clams_ledger::Utc>>| {
        time.map_or_else(|| "unbounded".to_owned(), utc)
    };
    let reasons = incomplete_reasons(receipt);
    let status = if reasons.is_empty() {
        receipt.status.as_str().to_owned()
    } else {
        format!("{} ({})", receipt.status.as_str(), reasons.join("; "))
    };
    let mut blocks = vec![fields([
        ("Status", status),
        ("Fiat", receipt.fiat.as_str().to_owned()),
        (
            "Cost method",
            crate::report::gains_policy::schedule_text(&receipt.policy),
        ),
        ("Disposed from (inclusive)", bound(range.start())),
        ("Disposed to (exclusive)", bound(range.end())),
        (
            "Journal generation",
            receipt.generation.generation.0.to_string(),
        ),
    ])];
    blocks.extend(
        designation_warnings(receipt)
            .into_iter()
            .map(Block::Paragraph),
    );
    let fiat = receipt.fiat.as_str();
    let headings = [
        "Disposed".to_owned(),
        "Leg".to_owned(),
        "Acquired".to_owned(),
        "Quantity (sat)".to_owned(),
        format!("Basis ({fiat})"),
        format!("Proceeds ({fiat})"),
        format!("Gain/loss ({fiat})"),
        "Status".to_owned(),
        "Settlement".to_owned(),
    ];
    let headings = headings.iter().map(String::as_str).collect::<Vec<_>>();
    if receipt.rows().is_empty() {
        blocks.push(Block::Paragraph("No disposals in this period.".to_owned()));
    } else {
        let mut rows = rows(receipt);
        rows.push(total_row(receipt)?);
        blocks.push(table(&headings, rows));
    }
    blocks.push(fields([
        ("Fee cost", format!("{} {fiat}", amount(receipt.fee_cost))),
        (
            "Disallowed loss",
            format!("{} {fiat}", amount(receipt.disallowed_loss)),
        ),
    ]));
    Ok(section(format!("Network: {}", receipt.network), blocks))
}

#[doc = "One row of cells per disposal selection."]
fn rows(receipt: &RealizedGainsReceipt) -> Vec<Vec<String>> {
    receipt
        .rows()
        .iter()
        .map(|row| {
            vec![
                utc(row.disposal_at),
                leg_name(row.leg).to_owned(),
                row.acquisition
                    .as_ref()
                    .map_or_else(String::new, |acquisition| utc(acquisition.at)),
                amount(row.quantity),
                match &row.cost_basis {
                    Basis::Known(value) => amount(*value),
                    Basis::Unknown { .. } => "unknown".to_owned(),
                },
                row.proceeds
                    .known()
                    .map_or_else(|| "unknown".to_owned(), signed_amount),
                row.gain.map_or_else(|| "n/a".to_owned(), signed),
                row.status.as_str().to_owned(),
                row.settlement.as_str().to_owned(),
            ]
        })
        .collect()
}

#[doc = "The known basis, proceeds and gain or loss across every row."]
fn total_row(receipt: &RealizedGainsReceipt) -> CliResult<Vec<String>> {
    let totals = receipt.report.totals();
    Ok(vec![
        "Known total".to_owned(),
        String::new(),
        String::new(),
        String::new(),
        amount(totals.known_basis()),
        signed_amount(totals.known_proceeds()),
        signed(totals.known_gain()?),
        String::new(),
        String::new(),
    ])
}

fn signed(gain: SignedGain) -> String {
    match gain {
        SignedGain::Gain(value) => amount(value),
        SignedGain::Loss(value) => negative(value),
    }
}

fn signed_amount(value: SignedAmount) -> String {
    match value {
        SignedAmount::NonNegative(value) => amount(value),
        SignedAmount::Negative(value) => negative(value),
    }
}
