#![doc = "The realized gains document, shown on the terminal and drawn as a PDF: each network's status, top summary with return percentage, and disposal rows with a known total."]

use clams_engine::{RealizedGainsReceipt, RealizedGainsRow};
use clams_lots::Basis;
use clams_reports::{
    document::{Block, Section},
    realized_gains::{SignedAmount, SignedGain},
};

use super::render::{designation_warnings, incomplete_reasons, leg_name};
use crate::{
    args::report::BtcDisplayUnit,
    display::{
        amount, btc_amount, btc_unit_label, decimal, has_sub_satoshi, msat_amount, negative,
        sat_amount, utc,
    },
    report::{
        document::{fields, push_fractional_sat_note, section, table},
        pagination::PageWindow,
    },
    storage::CliResult,
};

#[doc = "The document title of realized gains."]
pub(super) const TITLE: &str = "Realized gains";

#[doc = "Which disposal rows a realized-gains document includes."]
#[derive(Clone, Copy)]
pub(super) enum RowDisplay {
    #[doc = "Include every disposal row (used for PDF output)."]
    All,
    #[doc = "Include only one paginated slice of disposal rows."]
    Page(PageWindow),
    #[doc = "Omit the disposal table and show only status and summary."]
    SummaryOnly,
}

#[doc = "Columns optionally included in the disposal table when rows vary."]
#[derive(Clone, Copy)]
struct TableColumns {
    show_status: bool,
    show_settlement: bool,
    btc_unit: BtcDisplayUnit,
}

#[doc = "One section per network."]
pub(super) fn sections(
    receipts: &[RealizedGainsReceipt],
    btc_unit: BtcDisplayUnit,
    display: RowDisplay,
) -> CliResult<Vec<Section>> {
    receipts
        .iter()
        .map(|receipt| network_section(receipt, btc_unit, display))
        .collect()
}

fn network_section(
    receipt: &RealizedGainsReceipt,
    btc_unit: BtcDisplayUnit,
    display: RowDisplay,
) -> CliResult<Section> {
    let range = receipt.report.range();
    let bound =
        |time: Option<clams_ledger::Timestamp>| time.map_or_else(|| "unbounded".to_owned(), utc);
    let reasons = incomplete_reasons(receipt);
    let status = if reasons.is_empty() {
        receipt.status.as_str().to_owned()
    } else {
        format!("{} ({})", receipt.status.as_str(), reasons.join("; "))
    };
    let columns = TableColumns {
        show_status: receipt
            .rows()
            .iter()
            .any(|row| row.status.as_str() != "complete"),
        show_settlement: receipt
            .rows()
            .iter()
            .any(|row| row.settlement.as_str() != "final"),
        btc_unit,
    };
    let mut header_fields = vec![
        ("Status", status),
        ("Fiat", receipt.fiat.as_str().to_owned()),
        (
            "Cost method",
            crate::report::gains_policy::schedule_text(&receipt.policy),
        ),
        ("Disposed from (inclusive)", bound(range.start())),
        ("Disposed to (exclusive)", bound(range.end())),
    ];
    if !receipt.rows().is_empty() && !columns.show_settlement {
        header_fields.push(("Settlement", "all final".to_owned()));
    }
    let mut blocks = vec![fields(header_fields)];
    blocks.extend(
        designation_warnings(receipt)
            .into_iter()
            .map(Block::Paragraph),
    );
    blocks.push(Block::Heading("Summary".to_owned()));
    blocks.push(fields(summary_fields(receipt, btc_unit)?));
    append_disposals(&mut blocks, receipt, columns, display)?;
    let has_fraction = has_sub_satoshi(receipt.report.totals().quantity())
        || receipt
            .rows()
            .iter()
            .any(|row| has_sub_satoshi(row.quantity));
    push_fractional_sat_note(&mut blocks, btc_unit, has_fraction);
    Ok(section(format!("Network: {}", receipt.network), blocks))
}

fn append_disposals(
    blocks: &mut Vec<Block>,
    receipt: &RealizedGainsReceipt,
    columns: TableColumns,
    display: RowDisplay,
) -> CliResult<()> {
    let all_rows = receipt.rows();
    let (heading, shown) = match display {
        RowDisplay::SummaryOnly => return Ok(()),
        RowDisplay::All => (format!("Disposals: {}", all_rows.len()), all_rows),
        RowDisplay::Page(window) => {
            let shown = window.slice(all_rows);
            (
                page_heading(window.offset, shown.len(), all_rows.len()),
                shown,
            )
        }
    };
    blocks.push(Block::Heading(heading));
    if all_rows.is_empty() {
        blocks.push(Block::Paragraph("No disposals in this period.".to_owned()));
    } else if shown.is_empty() {
        blocks.push(Block::Paragraph("No disposals on this page.".to_owned()));
    } else {
        let headings = table_headings(receipt.fiat.as_str(), columns);
        let heading_refs = headings.iter().map(String::as_str).collect::<Vec<_>>();
        let mut table_rows = rows(shown, columns);
        table_rows.push(total_row(receipt, columns)?);
        blocks.push(table(&heading_refs, table_rows));
    }
    Ok(())
}

fn page_heading(offset: usize, shown: usize, total: usize) -> String {
    if offset == 0 && shown == total {
        format!("Disposals: {total}")
    } else if shown == 0 {
        format!("Disposals: 0 shown of {total}")
    } else {
        format!(
            "Disposals: {}-{} of {total}",
            offset.saturating_add(1),
            offset.saturating_add(shown)
        )
    }
}

fn summary_fields(
    receipt: &RealizedGainsReceipt,
    btc_unit: BtcDisplayUnit,
) -> CliResult<Vec<(&'static str, String)>> {
    let totals = receipt.report.totals();
    let fiat = receipt.fiat.as_str();
    let disposals = if totals.selection_count() == totals.disposal_count() {
        totals.disposal_count().to_string()
    } else {
        format!(
            "{} ({} selections)",
            totals.disposal_count(),
            totals.selection_count()
        )
    };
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
    let mut pairs = vec![
        ("Disposals", disposals),
        ("Disposed quantity", quantity_text),
        (
            "Known cost basis",
            format!("{} {fiat}", amount(totals.known_basis())),
        ),
        (
            "Known proceeds",
            format!("{} {fiat}", signed_amount(totals.known_proceeds())),
        ),
        (
            "Known realized gain",
            format!("{} {fiat}", signed(totals.known_gain()?)),
        ),
    ];
    if let Some(percent) = totals.known_return_percent()? {
        pairs.push(("Known return", format!("{}%", decimal(percent))));
    }
    pairs.push(("Fee cost", format!("{} {fiat}", amount(receipt.fee_cost))));
    if !receipt.disallowed_loss.value().is_zero() {
        pairs.push((
            "Disallowed loss",
            format!("{} {fiat}", amount(receipt.disallowed_loss)),
        ));
    }
    Ok(pairs)
}

fn table_headings(fiat: &str, columns: TableColumns) -> Vec<String> {
    let unit = btc_unit_label(columns.btc_unit);
    let mut headings = vec![
        "Disposed".to_owned(),
        "Leg".to_owned(),
        "Acquired".to_owned(),
        format!("Quantity ({unit})"),
        format!("Basis ({fiat})"),
        format!("Proceeds ({fiat})"),
        format!("Gain/loss ({fiat})"),
    ];
    if columns.show_status {
        headings.push("Status".to_owned());
    }
    if columns.show_settlement {
        headings.push("Settlement".to_owned());
    }
    headings
}

#[doc = "One row of cells per disposal selection."]
fn rows(shown: &[RealizedGainsRow], columns: TableColumns) -> Vec<Vec<String>> {
    shown
        .iter()
        .map(|row| {
            let mut cells = vec![
                utc(row.disposal_at),
                leg_name(row.leg).to_owned(),
                row.acquisition
                    .as_ref()
                    .map_or_else(String::new, |acquisition| utc(acquisition.at)),
                sat_amount(row.quantity, columns.btc_unit),
                match &row.cost_basis {
                    Basis::Known(value) => amount(*value),
                    Basis::Unknown { .. } => "unknown".to_owned(),
                },
                row.proceeds
                    .known()
                    .map_or_else(|| "unknown".to_owned(), signed_amount),
                row.gain.map_or_else(|| "n/a".to_owned(), signed),
            ];
            if columns.show_status {
                cells.push(row.status.as_str().to_owned());
            }
            if columns.show_settlement {
                cells.push(row.settlement.as_str().to_owned());
            }
            cells
        })
        .collect()
}

#[doc = "The disposed quantity, known basis, proceeds and gain or loss across every row."]
fn total_row(receipt: &RealizedGainsReceipt, columns: TableColumns) -> CliResult<Vec<String>> {
    let totals = receipt.report.totals();
    let mut cells = vec![
        "Known total".to_owned(),
        String::new(),
        String::new(),
        sat_amount(totals.quantity(), columns.btc_unit),
        amount(totals.known_basis()),
        signed_amount(totals.known_proceeds()),
        signed(totals.known_gain()?),
    ];
    if columns.show_status {
        cells.push(String::new());
    }
    if columns.show_settlement {
        cells.push(String::new());
    }
    Ok(cells)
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
