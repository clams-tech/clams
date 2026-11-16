#![doc = "Blocks the built-in report PDFs share: label/value fields, tables and the retained issues table."]

use clams_reports::document::{Block, Field, Section, Table};
use clams_storage_sqlite::api::JournalIssue;

use crate::storage::CliResult;

#[doc = "A fields block of `(label, value)` pairs, in order."]
pub(super) fn fields<'label>(pairs: impl IntoIterator<Item = (&'label str, String)>) -> Block {
    Block::Fields(
        pairs
            .into_iter()
            .map(|(label, value)| Field {
                label: label.to_owned(),
                value,
            })
            .collect(),
    )
}

#[doc = "A table block of `header` and already formatted `rows`."]
pub(super) fn table(header: &[&str], rows: Vec<Vec<String>>) -> Block {
    Block::Table(Table {
        header: header.iter().map(|heading| (*heading).to_owned()).collect(),
        rows,
    })
}

#[doc = "A section headed `heading` holding `blocks`."]
pub(super) fn section(heading: impl Into<String>, blocks: Vec<Block>) -> Section {
    Section {
        heading: heading.into(),
        blocks,
    }
}

#[doc = "The retained issues section: their counts and one row each with the reason `journals issues list` gives."]
pub(super) fn issues(
    issues: &[JournalIssue],
    declared: Option<u64>,
    evidence_complete: bool,
) -> CliResult<Section> {
    let rows = issues
        .iter()
        .map(|issue| {
            Ok(vec![
                issue.id.clone(),
                issue.kind.clone(),
                issue
                    .event_id
                    .as_ref()
                    .map_or_else(String::new, ToString::to_string),
                crate::journals::issue_report_reason(issue)?,
            ])
        })
        .collect::<CliResult<Vec<_>>>()?;
    let mut counts = vec![("Retained", issues.len().to_string())];
    counts.extend(declared.map(|declared| ("Declared", declared.to_string())));
    counts.push(("Evidence complete", evidence_complete.to_string()));
    let mut blocks = vec![fields(counts)];
    if !evidence_complete {
        blocks.push(Block::Paragraph(
            "Detailed evidence is incomplete; retained and declared counts differ.".to_owned(),
        ));
    }
    blocks.push(table(&["ID", "Kind", "Event", "Reason"], rows));
    Ok(section("Issues", blocks))
}
