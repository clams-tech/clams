#![doc = "Realized gains as PDF sections: each network's status banner, fiat, cost method, period, disposal rows and known totals."]

use clams_engine::RealizedGainsReceipt;
use clams_reports::document::{Block, Section};

use super::render::{ROW_HEADINGS, banner, context_text, designation_warnings, rows, totals_text};
use crate::{
    report::document::{fields, section, table},
    storage::CliResult,
};

#[doc = "The document title of a realized gains PDF."]
pub(super) const TITLE: &str = "Realized gains";

#[doc = "One section per network."]
pub(super) fn sections(receipts: &[RealizedGainsReceipt]) -> CliResult<Vec<Section>> {
    receipts
        .iter()
        .map(|receipt| {
            let range = receipt.report.range();
            let bound = |time: Option<clams_ledger::DateTime<clams_ledger::Utc>>| {
                time.map_or_else(|| "unbounded".to_owned(), |time| time.to_rfc3339())
            };
            let mut blocks = vec![Block::Paragraph(banner(receipt))];
            blocks.extend(
                designation_warnings(receipt)
                    .into_iter()
                    .map(Block::Paragraph),
            );
            blocks.extend([
                fields([
                    ("Disposed from (inclusive)", bound(range.start())),
                    ("Disposed to (exclusive)", bound(range.end())),
                ]),
                Block::Paragraph(context_text(receipt)),
                table(&ROW_HEADINGS, rows(receipt)),
                Block::Paragraph(totals_text(receipt)?),
            ]);
            Ok(section(format!("Network: {}", receipt.network), blocks))
        })
        .collect()
}
