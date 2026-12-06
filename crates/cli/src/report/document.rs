#![doc = "Report documents shown on the terminal and drawn as PDFs, and the blocks they share: label/value fields, tables and the retained issues table."]

use clams_engine::api::JournalIssue;
use clams_reports::document::{Block, Document, DocumentError, Field, Section, Table};

use crate::{args::report::BtcDisplayUnit, storage::CliResult};

#[doc = "Explains fractional satoshi figures in human and PDF reports when Lightning millisatoshis are non-zero."]
pub(super) const FRACTIONAL_SAT_NOTE: &str = "Note: fractional satoshi amounts reflect exact Lightning millisatoshis (1 sat = 1,000 msat). Use `--btc-unit msat` for whole millisatoshis or `--btc-unit btc` for BTC.";

#[doc = "Appends [`FRACTIONAL_SAT_NOTE`] when showing satoshis and any reported satoshi amount has non-zero millisatoshis."]
pub(super) fn push_fractional_sat_note(
    blocks: &mut Vec<Block>,
    btc_unit: BtcDisplayUnit,
    has_sub_satoshi: bool,
) {
    if btc_unit == BtcDisplayUnit::Sat && has_sub_satoshi {
        blocks.push(Block::Paragraph(FRACTIONAL_SAT_NOTE.to_owned()));
    }
}


#[doc = "Validates `title` and `sections` as one report document; a report with no network says so."]
fn build(title: &str, mut sections: Vec<Section>) -> Result<Document, DocumentError> {
    if sections.is_empty() {
        sections.push(Section {
            heading: "No networks".to_owned(),
            blocks: vec![Block::Paragraph(
                "The book has no retained source network to report.".to_owned(),
            )],
        });
    }
    Document::try_new(title.to_owned(), sections)
}

#[doc = "Validates `title` and `sections` as one report document, naming why a rejected one cannot be shown and ending with `recovery`, the other way to get the report."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Fails when the report exceeds the document bounds, holds a text it cannot show, or is malformed."]
pub(super) fn checked(title: &str, sections: Vec<Section>, recovery: &str) -> CliResult<Document> {
    build(title, sections).map_err(|error| {
        let message = match error {
            DocumentError::SectionCount
            | DocumentError::BlockCount
            | DocumentError::RowCount
            | DocumentError::TooLarge => {
                format!("the report is too large to show; narrow the report selection or {recovery}")
            }
            DocumentError::Text(_) => format!(
                "the report holds a label or note it cannot show: empty, too long or with a control character; rename the label or edit the note, or {recovery}"
            ),
            DocumentError::TableShape | DocumentError::EmptyFields => {
                "clams built a malformed report document; this is a bug, please report it"
                    .to_owned()
            }
            _ => format!("the report could not be formatted; {recovery}"),
        };
        crate::failure::context(message)(error)
    })
}

#[doc = "The terminal text of the report document of `title` and `sections`, within the CLI output limit."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Fails when the report exceeds the document bounds or its text the CLI output limit."]
pub(super) fn text(title: &str, sections: Vec<Section>) -> CliResult<String> {
    text_within(title, sections, super::bounded::MAX_CLI_OUTPUT_BYTES)
}

#[doc = "The terminal text of the report document of `title` and `sections`, refused once it would exceed `maximum` bytes."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Fails when the report exceeds the document bounds or its text `maximum` bytes."]
pub(super) fn text_within(
    title: &str,
    sections: Vec<Section>,
    maximum: usize,
) -> CliResult<String> {
    let document = checked(title, sections, "write it with --output FILE")?;
    crate::presentation::render_document(&document, maximum)
}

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

#[doc = "The retained issues section: their counts, then one row each with the reason `journals issues list` gives, the source event and the ID `journals issues get --issue` takes."]
pub(super) fn issues(
    issues: &[JournalIssue],
    declared: u64,
    evidence_complete: bool,
) -> CliResult<Section> {
    if issues.is_empty() && declared == 0 && evidence_complete {
        return Ok(section(
            "Issues",
            vec![Block::Paragraph("No accounting issues.".to_owned())],
        ));
    }
    let rows = issues
        .iter()
        .map(|issue| {
            Ok(vec![
                issue.kind.clone(),
                crate::journals::issue_report_reason(issue)?,
                issue
                    .event_id
                    .as_ref()
                    .map_or_else(String::new, ToString::to_string),
                issue.id.clone(),
            ])
        })
        .collect::<CliResult<Vec<_>>>()?;
    let mut blocks = vec![fields([
        ("Retained", issues.len().to_string()),
        ("Declared", declared.to_string()),
        ("Evidence complete", evidence_complete.to_string()),
    ])];
    if !evidence_complete {
        blocks.push(Block::Paragraph(
            "Detailed evidence is incomplete; retained and declared counts differ.".to_owned(),
        ));
    }
    blocks.push(match (rows.is_empty(), evidence_complete) {
        (false, _) => table(&["Kind", "Reason", "Event", "Issue ID"], rows),
        (true, true) => Block::Paragraph("No accounting issues.".to_owned()),
        (true, false) => Block::Paragraph(
            "No issue details are retained, so the declared issues cannot be listed.".to_owned(),
        ),
    });
    Ok(section("Issues", blocks))
}
