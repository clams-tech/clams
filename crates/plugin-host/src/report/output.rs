#![doc = r" Validates what a report plugin returns: text files with safe names and allowed media types, and a bounded document, or rejects all of it."]

use clams_reports::document::{Block, Document, Field, Section, Table};

use super::wit;

#[doc = r" Most files one render may return."]
pub const MAX_REPORT_FILES: usize = 16;
#[doc = r" Longest file name, in bytes."]
pub const MAX_FILE_NAME_BYTES: usize = 128;
#[doc = r" Most bytes across every file one render returns."]
pub const MAX_REPORT_FILE_BYTES: usize = 64 * 1024 * 1024;
#[doc = r" The media types a report file may have: text formats only."]
pub const REPORT_MEDIA_TYPES: [&str; 4] = [
    "text/csv",
    "text/plain",
    "application/json",
    "application/xml",
];

#[doc = r" One validated output file."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportFile {
    name: String,
    media_type: &'static str,
    contents: String,
}

impl ReportFile {
    #[doc = r" The file name: ASCII letters, digits, `.`, `-` and `_`, never a path or a PDF."]
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    #[doc = r" The media type, one of [`REPORT_MEDIA_TYPES`]."]
    #[must_use]
    pub const fn media_type(&self) -> &'static str {
        self.media_type
    }

    #[doc = r" The file's UTF-8 text."]
    #[must_use]
    pub fn contents(&self) -> &str {
        &self.contents
    }

    #[doc = r" Consumes the file and returns its UTF-8 bytes without cloning."]
    #[must_use]
    pub fn into_bytes(self) -> Vec<u8> {
        self.contents.into_bytes()
    }
}

#[doc = r" Everything a render returned, validated: at least one file or a document."]
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportOutput {
    #[doc = r" The files, in the order the plugin returned them, with distinct names ignoring case."]
    pub files: Vec<ReportFile>,
    #[doc = r" The document for the host to render to PDF."]
    pub document: Option<Document>,
}

const RESERVED_WINDOWS_NAMES: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

fn is_reserved_windows_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name);
    RESERVED_WINDOWS_NAMES
        .iter()
        .any(|reserved| stem.eq_ignore_ascii_case(reserved))
}

fn valid_name(name: &str) -> bool {
    name.len() <= MAX_FILE_NAME_BYTES
        && name.bytes().next().is_some_and(|byte| byte != b'.')
        && !name.ends_with('.')
        && !is_reserved_windows_name(name)
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
        && !name.to_ascii_lowercase().ends_with(".pdf")
}

fn file(file: wit::File, total: &mut usize) -> Result<ReportFile, String> {
    let shown = crate::error::plugin_text(&file.name, &[]);
    if !valid_name(&file.name) {
        return Err(format!(
            "file name {shown} must be 1 to {MAX_FILE_NAME_BYTES} bytes of ASCII letters, digits, ., - and _, not start with . and not be a .pdf"
        ));
    }
    let media_type = REPORT_MEDIA_TYPES
        .into_iter()
        .find(|allowed| *allowed == file.media_type)
        .ok_or_else(|| {
            format!(
                "file {shown} has media type {}; a report file must be one of {}",
                crate::error::plugin_text(&file.media_type, &[]),
                REPORT_MEDIA_TYPES.join(", ")
            )
        })?;
    *total = total
        .checked_add(file.contents.len())
        .filter(|total| *total <= MAX_REPORT_FILE_BYTES)
        .ok_or_else(|| format!("the files hold more than {MAX_REPORT_FILE_BYTES} bytes"))?;
    let contents = String::from_utf8(file.contents)
        .map_err(|error| format!("file {shown} is not UTF-8 text: {error}"))?;
    Ok(ReportFile {
        name: file.name,
        media_type,
        contents,
    })
}

fn block(block: wit::Block) -> Block {
    match block {
        wit::Block::Heading(text) => Block::Heading(text),
        wit::Block::Paragraph(text) => Block::Paragraph(text),
        wit::Block::Fields(fields) => Block::Fields(
            fields
                .into_iter()
                .map(|field| Field {
                    label: field.label,
                    value: field.value,
                })
                .collect(),
        ),
        wit::Block::Table(table) => Block::Table(Table {
            header: table.header,
            rows: table.rows,
        }),
    }
}

fn document(document: wit::Document) -> Result<Document, String> {
    let sections = document
        .sections
        .into_iter()
        .map(|section| Section {
            heading: section.heading,
            blocks: section.blocks.into_iter().map(block).collect(),
        })
        .collect();
    Document::try_new(document.title, sections).map_err(|error| error.to_string())
}

#[doc = r" Validates a render's output; the reason names the first rule it breaks."]
pub(crate) fn validate(output: wit::ReportOutput) -> Result<ReportOutput, String> {
    if output.files.len() > MAX_REPORT_FILES {
        return Err(format!("it returned more than {MAX_REPORT_FILES} files"));
    }
    if output.files.is_empty() && output.document.is_none() {
        return Err("it returned neither a file nor a document".to_owned());
    }
    let mut total = 0;
    let mut files: Vec<ReportFile> = Vec::with_capacity(output.files.len());
    for returned in output.files {
        let validated = file(returned, &mut total)?;
        if files
            .iter()
            .any(|other| other.name.eq_ignore_ascii_case(&validated.name))
        {
            return Err(format!("file name {} appears twice", validated.name));
        }
        files.push(validated);
    }
    Ok(ReportOutput {
        files,
        document: output.document.map(document).transpose()?,
    })
}
