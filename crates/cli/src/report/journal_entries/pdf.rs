#![doc = "Journal entries as PDF sections: the range, status, coverage and counts, one row per posting with labels in place of IDs, then the retained issues."]

use clams_engine::JournalEntriesReceipt;
use clams_reports::document::{Block, Section};

use super::render::{header_fields, instrument_suffix};
use crate::{
    report::document::{fields, issues, section, table},
    storage::CliResult,
};

const ROW_HEADINGS: [&str; 12] = [
    "Time (UTC)",
    "Journal",
    "Account",
    "Connection",
    "Instrument",
    "Asset",
    "Side",
    "Amount",
    "Role",
    "Tags",
    "Note",
    "Network",
];

#[doc = "The sections of a journal entries PDF."]
pub(super) fn sections(receipt: &JournalEntriesReceipt) -> CliResult<Vec<Section>> {
    let rows = receipt
        .report
        .rows()
        .iter()
        .map(|row| {
            let deleted = if row.connection_deleted() {
                " [deleted]"
            } else {
                ""
            };
            vec![
                row.timestamp().to_rfc3339(),
                row.journal_id().to_string(),
                row.account_label().to_owned(),
                format!("{}{deleted}", row.connection_label()),
                format!("{}{}", row.instrument_kind(), instrument_suffix(row)),
                format!("{} ({})", row.asset_code(), row.unit()),
                row.side().as_str().to_owned(),
                row.amount().to_string(),
                row.role().as_str().to_owned(),
                row.tags().join(","),
                row.note().unwrap_or_default().to_owned(),
                row.network()
                    .unwrap_or(clams_reports::UNSCOPED_NETWORK)
                    .to_owned(),
            ]
        })
        .collect::<Vec<_>>();
    let mut blocks = vec![fields(header_fields(receipt))];
    if rows.is_empty() {
        blocks.push(Block::Paragraph(
            "No posting rows in this range.".to_owned(),
        ));
    }
    blocks.push(table(&ROW_HEADINGS, rows));
    Ok(vec![
        section("Postings", blocks),
        issues(&receipt.issues, None, receipt.issue_evidence_complete)?,
    ])
}
