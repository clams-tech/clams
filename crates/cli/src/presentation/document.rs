#![doc = r" Renders a report document as terminal text: an underlined title, headed sections, aligned fields, tables and wrapped paragraphs."]

use clams_reports::document::{Block, Document, Section};

use super::session::plain;

use crate::{storage::CliResult, table};

#[doc = r" The text of `document`, with blank lines between its blocks."]
#[doc = r""]
#[doc = r" `--plain` keeps the same order with tab-separated tables and fields and no underlines."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Fails as soon as the text would exceed `maximum` bytes, before writing the rest."]
pub(crate) fn render(document: &Document, maximum: usize) -> CliResult<String> {
    let mut text = Text {
        text: String::new(),
        maximum,
    };
    heading(&mut text, document.title(), '=')?;
    for part in document.sections() {
        section(&mut text, part)?;
    }
    Ok(text.text)
}

#[doc = r" Terminal text that refuses to grow beyond `maximum` bytes."]
struct Text {
    text: String,
    maximum: usize,
}

impl Text {
    #[doc = r" Appends `line` on a line of its own."]
    fn line(&mut self, line: &str) -> CliResult<()> {
        let separator = usize::from(!self.text.is_empty());
        self.text
            .len()
            .checked_add(separator)
            .and_then(|length| length.checked_add(line.len()))
            .filter(|length| *length <= self.maximum)
            .ok_or_else(|| {
                format!(
                    "the report exceeds the {}-byte terminal output limit; narrow the report selection or write it with --output FILE",
                    self.maximum
                )
            })?;
        if separator > 0 {
            self.text.push('\n');
        }
        self.text.push_str(line);
        Ok(())
    }

    #[doc = r" Appends each of `lines` on a line of its own."]
    fn lines(&mut self, lines: impl IntoIterator<Item = String>) -> CliResult<()> {
        lines.into_iter().try_for_each(|line| self.line(&line))
    }
}

fn section(text: &mut Text, section: &Section) -> CliResult<()> {
    text.line("")?;
    heading(text, &section.heading, '-')?;
    for part in &section.blocks {
        text.line("")?;
        block(text, part)?;
    }
    Ok(())
}

fn block(text: &mut Text, block: &Block) -> CliResult<()> {
    match block {
        Block::Heading(heading) => text.line(heading),
        Block::Paragraph(paragraph) => text.line(&table::paragraph(paragraph)),
        Block::Fields(fields) => {
            let rows = fields
                .iter()
                .map(|field| vec![field.label.clone(), field.value.clone()])
                .collect::<Vec<_>>();
            let layout = table::Layout::fields(&rows);
            rows.iter()
                .try_for_each(|row| text.lines(layout.lines(row)))
        }
        Block::Table(contents) => {
            if contents.header.is_empty() {
                return Ok(());
            }
            let layout = table::Layout::table(&contents.header, &contents.rows);
            text.lines(layout.lines(&contents.header))?;
            contents
                .rows
                .iter()
                .try_for_each(|row| text.lines(layout.lines(row)))
        }
        _ => Ok(()),
    }
}

fn heading(text: &mut Text, heading: &str, rule: char) -> CliResult<()> {
    text.line(heading)?;
    if plain() {
        return Ok(());
    }
    text.line(&std::iter::repeat_n(rule, heading.chars().count()).collect::<String>())
}
