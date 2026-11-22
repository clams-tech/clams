#![doc = "The journal entries document, shown on the terminal and drawn as a PDF: the range, status, coverage and counts, each journal's postings as debits and credits under its time and connection, then the retained issues."]

use clams_engine::JournalEntriesReceipt;
use clams_ledger::EntrySide;
use clams_reports::{
    document::{Block, MAX_DOCUMENT_TEXT_BYTES, Section},
    journal_entries::JournalEntryRow,
};

use super::render::coverage_name;
use crate::{
    display::{amount, utc},
    report::document::{fields, issues, section, table},
    storage::CliResult,
};


#[doc = "The title of the journal entries report."]
pub(super) const TITLE: &str = "Journal entries";

const ROW_HEADINGS: [&str; 6] = ["Time", "Entry", "Account", "Asset", "Debit", "Credit"];

#[doc = "The sections of a journal entries report."]
pub(super) fn sections(receipt: &JournalEntriesReceipt) -> CliResult<Vec<Section>> {
    let rows = receipt
        .report
        .rows()
        .chunk_by(|left, right| left.journal_id() == right.journal_id())
        .flat_map(journal_rows)
        .collect::<Vec<_>>();
    let mut blocks = vec![fields(header_fields(receipt))];
    if rows.is_empty() {
        blocks.push(Block::Paragraph(
            "No posting rows in this range.".to_owned(),
        ));
    } else {
        blocks.push(table(&ROW_HEADINGS, rows));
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
fn header_fields(receipt: &JournalEntriesReceipt) -> Vec<(&'static str, String)> {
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
        (
            "Journals",
            format!(
                "{} selected; {} scanned; {} excluded",
                receipt.report.journal_count(),
                receipt.scanned_journals,
                receipt.excluded_journals,
            ),
        ),
        ("Postings", receipt.report.rows().len().to_string()),
        ("Networks", networks(receipt)),
        ("Journal generation", receipt.generation.0.to_string()),
    ]
}

#[doc = "The networks of the report's postings, each once, in posting order."]
fn networks(receipt: &JournalEntriesReceipt) -> String {
    let mut networks = Vec::new();
    for row in receipt.report.rows() {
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
fn journal_rows(postings: &[JournalEntryRow]) -> Vec<Vec<String>> {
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
            cells.extend(
                postings
                    .get(index)
                    .map_or_else(|| vec![String::new(); 4], |row| posting_cells(row, &source)),
            );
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
fn posting_cells(row: &JournalEntryRow, source: &str) -> Vec<String> {
    let value = amount(row.amount());
    let (debit, credit) = match row.side() {
        EntrySide::Debit => (value, String::new()),
        EntrySide::Credit => (String::new(), value),
    };
    let asset = crate::display::asset_unit(row.asset_code(), row.unit());
    let own = provenance(row);
    let account = if own == source {
        row.account_label().to_owned()
    } else {
        format!("{} ({own})", row.account_label())
    };
    vec![account, asset, debit, credit]
}
