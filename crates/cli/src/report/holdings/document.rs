#![doc = "The holdings document, shown on the terminal and drawn as a PDF: typed quantities, basis, cached pricing, custody by connection and remaining acquisition lots."]

use std::collections::BTreeMap;

use clams_engine::{HoldingsReceipt, rates::RateLookup};
use clams_ledger::{Amount, ConnectionId, Timestamp};
use clams_lots::Basis;
use clams_reports::{
    document::{Block, Section},
    holdings::HoldingGain,
};

use crate::{
    args::report::BtcDisplayUnit,
    display::{
        amount, btc_amount, btc_unit_label, decimal, has_sub_satoshi, msat_amount, negative,
        sat_amount, utc,
    },
    report::{
        document::{fields, push_fractional_sat_note, section, table},
        lots::json::input_coverage_name,
        pagination::PageWindow,
    },
};

const MISSING_HISTORY_DETAIL: &str = "earlier acquisition history is missing";

#[doc = "The title of the holdings report."]
pub(super) const TITLE: &str = "Bitcoin holdings";

#[doc = "One section per network; `labels` names the connections that hold custody or have gaps."]
pub(super) fn sections(
    receipts: &[HoldingsReceipt],
    labels: &BTreeMap<ConnectionId, String>,
    btc_unit: BtcDisplayUnit,
    summary_only: bool,
    window: Option<PageWindow>,
) -> Vec<Section> {
    let unit = btc_unit_label(btc_unit);
    let custody_heading = format!("Quantity ({unit})");
    receipts
        .iter()
        .map(|receipt| {
            let mut blocks = vec![fields(status_fields(receipt))];
            append_issues(&mut blocks, receipt, labels, btc_unit);
            blocks.push(Block::Heading("Summary".to_owned()));
            blocks.push(fields(total_fields(receipt, btc_unit)));
            if !receipt.connections.is_empty() {
                blocks.push(Block::Heading("Custody by connection".to_owned()));
                blocks.push(table(
                    &["Connection", custody_heading.as_str()],
                    receipt
                        .connections
                        .iter()
                        .map(|custody| {
                            vec![
                                labels
                                    .get(&custody.connection_id)
                                    .cloned()
                                    .unwrap_or_else(|| custody.connection_id.to_string()),
                                sat_amount(custody.quantity, btc_unit),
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
                if summary_only {
                    blocks.push(Block::Paragraph(
                        "Pass --lots to show individual acquisition lots.".to_owned(),
                    ));
                } else {
                    blocks.push(lot_table(receipt, btc_unit, window));
                }
            }
            let totals = receipt.report.totals();
            let has_fraction = has_sub_satoshi(totals.quantity())
                || has_sub_satoshi(totals.custody_quantity())
                || has_sub_satoshi(totals.in_transit_quantity())
                || has_sub_satoshi(totals.unknown_basis_quantity())
                || has_sub_satoshi(receipt.history_gap_quantity)
                || receipt
                    .report
                    .rows()
                    .iter()
                    .any(|row| has_sub_satoshi(row.lot().remaining_quantity()))
                || receipt
                    .connections
                    .iter()
                    .any(|custody| has_sub_satoshi(custody.quantity));
            push_fractional_sat_note(&mut blocks, btc_unit, has_fraction);
            section(format!("Network: {}", receipt.network), blocks)
        })
        .collect()
}

fn append_issues(
    blocks: &mut Vec<Block>,
    receipt: &HoldingsReceipt,
    labels: &BTreeMap<ConnectionId, String>,
    btc_unit: BtcDisplayUnit,
) {
    let mut gap_issue_count = 0_usize;
    for issue in receipt.report.context().coverage.issues() {
        if issue.detail() == MISSING_HISTORY_DETAIL {
            gap_issue_count = gap_issue_count.saturating_add(1);
        } else {
            blocks.push(Block::Paragraph(issue.detail().to_owned()));
        }
    }
    if receipt.history_gaps > 0 || gap_issue_count > 0 {
        let unit = btc_unit_label(btc_unit);
        let qty = receipt.report.totals().quantity();
        let gap = receipt.history_gap_quantity;
        let net_text = if qty.value() >= gap.value() {
            match qty.checked_sub(gap) {
                Ok(net) => sat_amount(net, btc_unit),
                Err(error) => error.to_string(),
            }
        } else {
            match gap.checked_sub(qty) {
                Ok(net) => format!("-{}", sat_amount(net, btc_unit)),
                Err(error) => error.to_string(),
            }
        };
        blocks.push(Block::Heading("History gaps & reconciliation".to_owned()));
        blocks.push(Block::Paragraph(format!(
            "{} unfunded spends ({} {unit}) had no earlier funding record. Holdings reflects {} {unit} in funded open lots; subtracting unfunded spends reconciles to {} {unit} net owned BTC (matching the balance sheet).",
            receipt.history_gaps,
            sat_amount(gap, btc_unit),
            sat_amount(qty, btc_unit),
            net_text,
        )));
        if !receipt.history_gap_wallets.is_empty() {
            let rows = receipt
                .history_gap_wallets
                .iter()
                .map(|wallet| {
                    let name = labels
                        .get(&wallet.connection_id)
                        .cloned()
                        .unwrap_or_else(|| wallet.connection_id.to_string());
                    vec![
                        name,
                        wallet.gap_count.to_string(),
                        format!("{} {unit}", sat_amount(wallet.quantity, btc_unit)),
                        format!("clams connection get {}", wallet.connection_id),
                    ]
                })
                .collect();
            blocks.push(table(
                &["Wallet", "Gaps", "Unfunded amount", "Next step"],
                rows,
            ));
        }
    }
}

#[doc = "The cutoff and history status of one network."]
fn status_fields(receipt: &HoldingsReceipt) -> Vec<(&'static str, String)> {
    let report = &receipt.report;
    let mut pairs = vec![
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
    ];
    if receipt.history_gaps > 0 {
        pairs.push(("History gaps", receipt.history_gaps.to_string()));
    }
    pairs
}

#[doc = "The totals and market price of one network."]
fn total_fields(
    receipt: &HoldingsReceipt,
    btc_unit: BtcDisplayUnit,
) -> Vec<(&'static str, String)> {
    let totals = receipt.report.totals();
    let fiat = receipt.fiat.as_str();
    let unit = btc_unit_label(btc_unit);
    let quantity_text = match btc_unit {
        BtcDisplayUnit::Sat => format!(
            "{} sat ({} BTC)",
            amount(totals.quantity()),
            btc_amount(totals.quantity())
        ),
        BtcDisplayUnit::Msat => format!(
            "{} msat ({} BTC)",
            msat_amount(totals.quantity()),
            btc_amount(totals.quantity())
        ),
        BtcDisplayUnit::Btc => format!("{} BTC", btc_amount(totals.quantity())),
    };
    let mut pairs = vec![("Quantity", quantity_text)];
    if !totals.in_transit_quantity().value().is_zero() {
        pairs.push((
            "In custody",
            format!("{} {unit}", sat_amount(totals.custody_quantity(), btc_unit)),
        ));
        pairs.push((
            "In transit",
            format!(
                "{} {unit}",
                sat_amount(totals.in_transit_quantity(), btc_unit)
            ),
        ));
    }
    let has_unknown_basis = !totals.unknown_basis_quantity().value().is_zero();
    if has_unknown_basis {
        pairs.push((
            "Unknown cost basis",
            format!(
                "{} {unit}",
                sat_amount(totals.unknown_basis_quantity(), btc_unit)
            ),
        ));
    }
    pairs.push((
        "Known cost basis",
        format!("{} {fiat}", amount(totals.known_basis())),
    ));
    pairs.push((
        "Market price",
        price_text(&receipt.market_rate, &receipt.fiat),
    ));
    pairs.push(("Market value", value_text(totals.total_value(), fiat)));
    if has_unknown_basis {
        pairs.push((
            "Value with unknown cost basis",
            value_text(totals.unknown_basis_value(), fiat),
        ));
    }
    pairs.push((
        "Known unrealized gain",
        gain_text(totals.known_gain(), fiat),
    ));
    if let Some(percent) = totals.known_return_percent() {
        pairs.push(("Known unrealized return", format!("{}%", decimal(percent))));
    }
    pairs
}

fn price_text(lookup: &RateLookup, fiat: &clams_rates::FiatCode) -> String {
    match lookup {
        RateLookup::Found(rate) => {
            let seconds = rate.at().unix_seconds();
            let hour = Timestamp::from_timestamp(seconds, 0)
                .map_or_else(|| format!("UTC hour {seconds}"), utc);
            let price = crate::display::decimal_text(&rate.price().to_string());
            format!(
                "{price} {}/BTC at {hour} ({}, {})",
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
        _ => format!(
            "unpriced: unknown cached rate; run {}",
            crate::rates::sync_command(fiat)
        ),
    }
}

#[doc = "The remaining lots, one row each, followed by a Total row from the precomputed network totals."]
fn lot_table(
    receipt: &HoldingsReceipt,
    btc_unit: BtcDisplayUnit,
    window: Option<PageWindow>,
) -> Block {
    let fiat = receipt.fiat.as_str();
    let unit = btc_unit_label(btc_unit);
    let totals = receipt.report.totals();
    let visible = match window {
        Some(window) => window.slice(receipt.report.rows()),
        None => receipt.report.rows(),
    };
    let mut rows: Vec<Vec<String>> = visible
        .iter()
        .map(|row| {
            let basis = match row.basis() {
                Basis::Known(value) => amount(*value),
                Basis::Unknown { .. } => "unknown".to_owned(),
            };
            vec![
                utc(row.lot().acquisition().recognized_at()),
                sat_amount(row.lot().remaining_quantity(), btc_unit),
                basis,
                row.value().map_or_else(|| "unpriced".to_owned(), amount),
                row.gain().map_or_else(|| "unknown".to_owned(), signed),
            ]
        })
        .collect();
    let basis_total = if totals.unknown_basis_quantity().value().is_zero() {
        amount(totals.known_basis())
    } else {
        format!("{} (known)", amount(totals.known_basis()))
    };
    rows.push(vec![
        "Total".to_owned(),
        sat_amount(totals.quantity(), btc_unit),
        basis_total,
        totals
            .total_value()
            .map_or_else(|| "unpriced".to_owned(), amount),
        totals
            .known_gain()
            .map_or_else(|| "unknown".to_owned(), signed),
    ]);
    table(
        &[
            "Acquired",
            &format!("Remaining ({unit})"),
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
        _ => "unknown".to_owned(),
    }
}
