#![doc = "Balance history as PDF sections: the calendar, then per network one table of sample statuses and one of account rows keyed by cutoff, then the retained issues."]

use clams_engine::balance_history::{BalanceHistoryReceipt, BalanceHistoryRequest};
use clams_reports::document::{Block, Section};

use super::human::{ROW_HEADINGS, rows};
use crate::{
    report::{
        document::{fields, issues, section, table},
        human::origin_text,
        journal_coverage,
    },
    storage::CliResult,
};

#[doc = "The document title of a balance history PDF."]
pub(super) const TITLE: &str = "Balance history";

#[doc = "The sections of a balance history PDF."]
pub(super) fn sections(
    receipt: &BalanceHistoryReceipt,
    request: &BalanceHistoryRequest,
) -> CliResult<Vec<Section>> {
    let mut sections = vec![section(
        "Calendar",
        vec![
            fields([
                ("From (inclusive)", request.from.to_rfc3339()),
                ("To (inclusive)", request.to.to_rfc3339()),
                ("Interval", request.interval.as_str().to_owned()),
                ("Timezone", request.timezone.to_string()),
                ("Source journals", receipt.scanned_journals.to_string()),
                ("Excluded journals", receipt.excluded_journals.to_string()),
            ]),
            Block::Paragraph(
                "Direct and subtree are overlapping views; do not add them together.".to_owned(),
            ),
        ],
    )];
    for network in &receipt.networks {
        let samples = network
            .samples
            .iter()
            .map(|sample| {
                vec![
                    sample.as_of().to_rfc3339(),
                    sample.status().as_str().to_owned(),
                    journal_coverage(sample.coverage()).to_owned(),
                    origin_text(sample.origin()),
                ]
            })
            .collect();
        let accounts = network
            .samples
            .iter()
            .flat_map(|sample| {
                let cutoff = sample.as_of().to_rfc3339();
                rows(sample).into_iter().map(move |row| {
                    let mut cells = vec![cutoff.clone()];
                    cells.extend(row);
                    cells
                })
            })
            .collect();
        let mut header = vec!["Cutoff (inclusive)"];
        header.extend(ROW_HEADINGS);
        sections.push(section(
            format!("Network: {}", network.network),
            vec![
                table(
                    &["Cutoff (inclusive)", "Status", "Coverage", "Origin"],
                    samples,
                ),
                table(&header, accounts),
            ],
        ));
    }
    sections.push(issues(
        &receipt.issues,
        Some(receipt.generation.issue_count),
        receipt.issue_evidence_complete,
    )?);
    Ok(sections)
}
