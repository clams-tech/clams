#![doc = "The journal entries document, shown on the terminal and drawn as a PDF: the range, status, coverage and counts, each journal's postings separated cleanly with per-asset debit/credit totals, then the retained issues."]

use clams_engine::JournalEntriesReceipt;
use clams_ledger::{Amount, EntrySide};
use clams_reports::{
    document::{Block, MAX_DOCUMENT_TEXT_BYTES, Section},
    journal_entries::{JournalAssetTotal, JournalEntryRow},
};

use super::render::coverage_name;
use crate::{
    args::report::BtcDisplayUnit,
    display::{amount, asset_unit, has_sub_satoshi, sat_amount, utc},
    report::document::{fields, issues, push_fractional_sat_note, section, table},
    storage::CliResult,
};


#[doc = "The title of the journal entries report."]
pub(super) const TITLE: &str = "Journal entries";

const ROW_HEADINGS: [&str; 6] = ["Time", "Entry", "Account", "Asset", "Debit", "Credit"];

#[doc = "The sections of a journal entries report."]
pub(super) fn sections(
    receipt: &JournalEntriesReceipt,
    btc_unit: BtcDisplayUnit,
) -> CliResult<Vec<Section>> {
    sections_for_rows(receipt, receipt.report.rows(), btc_unit)
}

#[doc = "The sections of a journal entries report for one displayed row slice."]
pub(super) fn sections_for_rows(
    receipt: &JournalEntriesReceipt,
    displayed_rows: &[JournalEntryRow],
    btc_unit: BtcDisplayUnit,
) -> CliResult<Vec<Section>> {
    let mut rows = Vec::new();
    for (index, group) in displayed_rows
        .chunk_by(|left, right| left.journal_id() == right.journal_id())
        .enumerate()
    {
        if index > 0 {
            rows.push(vec![String::new(); ROW_HEADINGS.len()]);
        }
        rows.extend(journal_rows(group, btc_unit));
    }
    let mut blocks = vec![fields(header_fields(receipt, displayed_rows))];
    if rows.is_empty() {
        blocks.push(Block::Paragraph(
            "No posting rows in this range.".to_owned(),
        ));
    } else {
        let totals = receipt.report.asset_totals()?;
        if !totals.is_empty() {
            blocks.push(Block::Heading("Summary".to_owned()));
            blocks.push(totals_table(&totals, btc_unit));
        }
        blocks.push(Block::Heading("Entries".to_owned()));
        blocks.push(table(&ROW_HEADINGS, rows));
        let has_fraction = displayed_rows.iter().any(|row| {
            is_satoshi(row.unit(), row.amount().precision()) && has_sub_satoshi(row.amount())
        });
        push_fractional_sat_note(&mut blocks, btc_unit, has_fraction);
    }
    Ok(vec![
        section("Postings", blocks),
        issues(
            &receipt.issues,
            receipt.published.issue_count,
            receipt.issue_evidence_complete,
        )?,
    ])
}

#[doc = "The range, status, coverage and counts of the report."]
fn header_fields(
    receipt: &JournalEntriesReceipt,
    displayed_rows: &[JournalEntryRow],
) -> Vec<(&'static str, String)> {
    let range = receipt.report.range();
    vec![
        (
            "From (inclusive)",
            range.start().map_or_else(|| "unbounded".to_owned(), utc),
        ),
        (
            "To (exclusive)",
            range.end().map_or_else(|| "unbounded".to_owned(), utc),
        ),
        ("Status", receipt.report.status().as_str().to_owned()),
        (
            "Coverage",
            coverage_name(receipt.coverage.input()).to_owned(),
        ),
        ("Journals", journals_summary(receipt)),
        ("Postings", displayed_rows.len().to_string()),
        ("Networks", networks(displayed_rows)),
    ]
}

fn journals_summary(receipt: &JournalEntriesReceipt) -> String {
    let selected = receipt.report.journal_count();
    let scanned = receipt.scanned_journals;
    let excluded = receipt.excluded_journals;
    let selected_u64 = u64::try_from(selected).unwrap_or(u64::MAX);
    if selected_u64 == scanned && excluded == 0 {
        return selected.to_string();
    }
    let mut qualifiers = Vec::new();
    if selected_u64 != scanned {
        qualifiers.push(format!("{scanned} scanned"));
    }
    if excluded > 0 {
        qualifiers.push(format!("{excluded} excluded"));
    }
    format!("{selected} selected ({})", qualifiers.join("; "))
}

#[doc = "The networks of the report's postings, each once, in posting order."]
fn networks(rows: &[JournalEntryRow]) -> String {
    let mut networks = Vec::new();
    for row in rows {
        let network = row.network().unwrap_or(clams_reports::UNSCOPED_NETWORK);
        if !networks.contains(&network) {
            networks.push(network);
        }
    }
    if networks.is_empty() {
        "none".to_owned()
    } else {
        networks.join(", ")
    }
}

#[doc = "One journal's postings; the time and its description lines run down the first rows."]
#[doc = "The entry names the first posting's connection and instrument; a posting from another one names its own beside its account."]
fn journal_rows(postings: &[JournalEntryRow], btc_unit: BtcDisplayUnit) -> Vec<Vec<String>> {
    let Some(first) = postings.first() else {
        return Vec::new();
    };
    let source = provenance(first);
    let mut entry = vec![source.clone()];
    entry.extend(tag_lines(first.tags()));
    entry.extend(first.note().map(|note| format!("note: {note}")));
    let height = postings.len().max(entry.len());
    (0..height)
        .map(|index| {
            let time = if index == 0 {
                utc(first.timestamp())
            } else {
                String::new()
            };
            let mut cells = vec![time, entry.get(index).cloned().unwrap_or_default()];
            cells.extend(postings.get(index).map_or_else(
                || vec![String::new(); 4],
                |row| posting_cells(row, &source, btc_unit),
            ));
            cells
        })
        .collect()
}

#[doc = "A journal's tags as `tags:` lines, each holding as many whole tags as fit one document cell."]
fn tag_lines(tags: &[String]) -> Vec<String> {
    const PREFIX: &str = "tags: ";
    let mut lines = Vec::<String>::new();
    for tag in tags {
        match lines.last_mut() {
            Some(line)
                if line.len().saturating_add(2).saturating_add(tag.len())
                    <= MAX_DOCUMENT_TEXT_BYTES =>
            {
                line.push_str(", ");
                line.push_str(tag);
            }
            Some(_) | None => lines.push(format!("{PREFIX}{tag}")),
        }
    }
    lines
}

#[doc = "The connection a posting came from, with a deleted mark and its instrument's label."]
fn provenance(row: &JournalEntryRow) -> String {
    let mut text = row.connection_label().to_owned();
    if row.connection_deleted() {
        text.push_str(" [deleted]");
    }
    if let Some(label) = row.instrument_label() {
        text.push_str(" · ");
        text.push_str(label);
    }
    text
}

#[doc = "A posting's account, asset, debit and credit; the account names the posting's own provenance when it differs from the entry's `source`."]
fn posting_cells(row: &JournalEntryRow, source: &str, btc_unit: BtcDisplayUnit) -> Vec<String> {
    let value = format_posting_amount(row.amount(), row.unit(), btc_unit);
    let (debit, credit) = match row.side() {
        EntrySide::Debit => (value, String::new()),
        EntrySide::Credit => (String::new(), value),
    };
    let asset = format_asset_label(
        row.asset_code(),
        row.unit(),
        row.amount().precision(),
        btc_unit,
    );
    let own = provenance(row);
    let account = if own == source {
        row.account_label().to_owned()
    } else {
        format!("{} ({own})", row.account_label())
    };
    vec![account, asset, debit, credit]
}

fn totals_table(totals: &[JournalAssetTotal], btc_unit: BtcDisplayUnit) -> Block {
    let rows = totals
        .iter()
        .map(|total| {
            vec![
                format_asset_label(
                    total.asset_code(),
                    total.unit(),
                    total.debit().precision(),
                    btc_unit,
                ),
                format_posting_amount(total.debit(), total.unit(), btc_unit),
                format_posting_amount(total.credit(), total.unit(), btc_unit),
            ]
        })
        .collect();
    table(&["Asset", "Debit", "Credit"], rows)
}

fn is_satoshi(unit: &str, precision: u8) -> bool {
    unit == "sat" && precision == 3
}

fn format_asset_label(code: &str, unit: &str, precision: u8, btc_unit: BtcDisplayUnit) -> String {
    if is_satoshi(unit, precision) {
        match btc_unit {
            BtcDisplayUnit::Btc => code.to_owned(),
            BtcDisplayUnit::Msat => asset_unit(code, "msat"),
            BtcDisplayUnit::Sat => asset_unit(code, unit),
        }
    } else {
        asset_unit(code, unit)
    }
}

fn format_posting_amount(value: Amount, unit: &str, btc_unit: BtcDisplayUnit) -> String {
    if is_satoshi(unit, value.precision()) {
        sat_amount(value, btc_unit)
    } else {
        amount(value)
    }
}
