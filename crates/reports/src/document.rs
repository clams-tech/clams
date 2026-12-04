#![doc = r" A bounded, presentation-neutral report document: a title and sections of headings, paragraphs, label/value fields and tables."]

#[doc = r" Longest title, heading, paragraph, field or cell text, in bytes."]
pub const MAX_DOCUMENT_TEXT_BYTES: usize = 4_096;
#[doc = r" Most sections in one document."]
pub const MAX_SECTIONS: usize = 256;
#[doc = r" Most blocks in one section."]
pub const MAX_SECTION_BLOCKS: usize = 1_024;
#[doc = r" Most columns in one table."]
pub const MAX_TABLE_COLUMNS: usize = 16;
#[doc = r" Most body rows across every table of one document."]
pub const MAX_DOCUMENT_ROWS: usize = 200_000;
#[doc = r" Most text bytes across one document."]
pub const MAX_DOCUMENT_BYTES: usize = 32 * 1024 * 1024;

#[doc = r" Why a document was rejected."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DocumentError {
    #[doc = r" A text is empty where text is required, too long or holds a control character."]
    #[error(
        "document {0} must be 1 to {MAX_DOCUMENT_TEXT_BYTES} bytes of text with no control characters"
    )]
    Text(&'static str),
    #[doc = r" The document has no section or more than [`MAX_SECTIONS`]."]
    #[error("a document must have 1 to {MAX_SECTIONS} sections")]
    SectionCount,
    #[doc = r" A section has no block or more than [`MAX_SECTION_BLOCKS`]."]
    #[error("a document section must have 1 to {MAX_SECTION_BLOCKS} blocks")]
    BlockCount,
    #[doc = r" A table has no column or more than [`MAX_TABLE_COLUMNS`], or a row of another width."]
    #[error(
        "a document table must have 1 to {MAX_TABLE_COLUMNS} columns and every row as many cells as its header"
    )]
    TableShape,
    #[doc = r" The fields block is empty."]
    #[error("a document fields block must have at least one field")]
    EmptyFields,
    #[doc = r" The tables hold more than [`MAX_DOCUMENT_ROWS`] rows in total."]
    #[error("a document's tables may hold at most {MAX_DOCUMENT_ROWS} rows in total")]
    RowCount,
    #[doc = r" The document's text exceeds [`MAX_DOCUMENT_BYTES`]."]
    #[error("a document may hold at most {MAX_DOCUMENT_BYTES} bytes of text")]
    TooLarge,
}

#[doc = r" One label and its value."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    #[doc = r" The label, such as `Tax year`."]
    pub label: String,
    #[doc = r" The value, possibly empty."]
    pub value: String,
}

#[doc = r" A table: a header row and body rows of the same width."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    #[doc = r" The column headings."]
    pub header: Vec<String>,
    #[doc = r" The body rows, each with one cell per heading."]
    pub rows: Vec<Vec<String>>,
}

#[doc = r" One block of a section, laid out in order."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    #[doc = r" A subheading."]
    Heading(String),
    #[doc = r" A paragraph of running text."]
    Paragraph(String),
    #[doc = r" Label/value pairs."]
    Fields(Vec<Field>),
    #[doc = r" A table."]
    Table(Table),
}

#[doc = r" A headed section of blocks."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    #[doc = r" The section heading."]
    pub heading: String,
    #[doc = r" The section's blocks, in order."]
    pub blocks: Vec<Block>,
}

#[doc = r" A validated document: within every bound above, with no control characters in its text."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Document {
    title: String,
    sections: Vec<Section>,
}

#[doc = r" Running totals while a document is validated."]
#[derive(Default)]
struct Budget {
    rows: usize,
    bytes: usize,
}

impl Budget {
    fn text(
        &mut self,
        text: &str,
        what: &'static str,
        required: bool,
    ) -> Result<(), DocumentError> {
        let invalid = (required && text.is_empty())
            || text.len() > MAX_DOCUMENT_TEXT_BYTES
            || text.chars().any(char::is_control);
        if invalid {
            return Err(DocumentError::Text(what));
        }
        self.bytes = self
            .bytes
            .checked_add(text.len())
            .filter(|bytes| *bytes <= MAX_DOCUMENT_BYTES)
            .ok_or(DocumentError::TooLarge)?;
        Ok(())
    }

    fn table(&mut self, table: &Table) -> Result<(), DocumentError> {
        let width = table.header.len();
        if width == 0
            || width > MAX_TABLE_COLUMNS
            || table.rows.iter().any(|row| row.len() != width)
        {
            return Err(DocumentError::TableShape);
        }
        self.rows = self
            .rows
            .checked_add(table.rows.len())
            .filter(|rows| *rows <= MAX_DOCUMENT_ROWS)
            .ok_or(DocumentError::RowCount)?;
        for heading in &table.header {
            self.text(heading, "table heading", false)?;
        }
        for cell in table.rows.iter().flatten() {
            self.text(cell, "table cell", false)?;
        }
        Ok(())
    }

    fn block(&mut self, block: &Block) -> Result<(), DocumentError> {
        match block {
            Block::Heading(text) => self.text(text, "subheading", true),
            Block::Paragraph(text) => self.text(text, "paragraph", true),
            Block::Fields(fields) => {
                if fields.is_empty() {
                    return Err(DocumentError::EmptyFields);
                }
                for field in fields {
                    self.text(&field.label, "field label", true)?;
                    self.text(&field.value, "field value", false)?;
                }
                Ok(())
            }
            Block::Table(table) => self.table(table),
        }
    }
}

impl Document {
    #[doc = r" Validates a document."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`DocumentError`] for a missing or oversized text, a control character, an empty"]
    #[doc = r" or oversized section list, section, fields block or table, a ragged table, or a document"]
    #[doc = r" past its total row or byte bound."]
    pub fn try_new(title: String, sections: Vec<Section>) -> Result<Self, DocumentError> {
        let mut budget = Budget::default();
        budget.text(&title, "title", true)?;
        if sections.is_empty() || sections.len() > MAX_SECTIONS {
            return Err(DocumentError::SectionCount);
        }
        for section in &sections {
            budget.text(&section.heading, "section heading", true)?;
            if section.blocks.is_empty() || section.blocks.len() > MAX_SECTION_BLOCKS {
                return Err(DocumentError::BlockCount);
            }
            for block in &section.blocks {
                budget.block(block)?;
            }
        }
        Ok(Self { title, sections })
    }

    #[doc = r" The document title."]
    #[must_use]
    pub fn title(&self) -> &str {
        &self.title
    }

    #[doc = r" The sections, in order."]
    #[must_use]
    pub fn sections(&self) -> &[Section] {
        &self.sections
    }
}
