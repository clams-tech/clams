#![doc = "Holdings as PDF sections: each network's cutoff, status, coverage issues, totals, market price and remaining lots."]

use clams_engine::HoldingsReceipt;
use clams_reports::document::{Block, Section};

use super::human::{LOT_HEADINGS, lot_rows, status_fields, total_fields};
use crate::report::document::{fields, section, table};

#[doc = "One section per network."]
pub(super) fn sections(receipts: &[HoldingsReceipt]) -> Vec<Section> {
    receipts
        .iter()
        .map(|receipt| {
            let mut blocks = vec![fields(status_fields(receipt))];
            blocks.extend(
                receipt
                    .report
                    .context()
                    .coverage
                    .issues()
                    .iter()
                    .map(|issue| Block::Paragraph(issue.detail().to_owned())),
            );
            blocks.push(fields(total_fields(receipt)));
            blocks.push(Block::Heading(format!(
                "Remaining lots: {}",
                receipt.report.rows().len()
            )));
            blocks.push(table(&LOT_HEADINGS, lot_rows(receipt)));
            section(format!("Network: {}", receipt.network), blocks)
        })
        .collect()
}
