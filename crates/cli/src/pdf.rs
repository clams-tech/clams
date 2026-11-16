#![doc = r" Renders a report document to PDF: text, table rules and page breaks in the standard Helvetica fonts, with no scripts, links, annotations, forms, attachments or external references."]

mod encoding;
mod layout;
mod metrics;
mod table;
mod wrap;
mod write;

use std::fmt;

use clams_reports::document::Document;

#[doc = r" Why a document could not be rendered to PDF."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PdfError {
    #[doc = r" A text holds a character outside the `WinAnsi` set the standard fonts can show."]
    Unencodable(char),
    #[doc = r" The document needs more pages than a PDF object number can count."]
    TooManyPages,
}

impl fmt::Display for PdfError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unencodable(character) => write!(
                formatter,
                "the report holds the character U+{:04X}, which the PDF's standard Helvetica font cannot show; a report PDF may use only Latin-1 letters and common punctuation",
                u32::from(*character)
            ),
            Self::TooManyPages => {
                formatter.write_str("the report document needs more pages than a PDF can number")
            }
        }
    }
}

impl std::error::Error for PdfError {}

#[doc = r" The page size a PDF is laid out on."]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, clap::ValueEnum)]
pub(crate) enum Paper {
    #[doc = r" ISO A4, 210 by 297 millimetres."]
    #[default]
    A4,
    #[doc = r" US Letter, 8.5 by 11 inches."]
    Letter,
}

impl Paper {
    #[doc = r" The page width, in points."]
    const fn width(self) -> f32 {
        match self {
            Self::A4 => 595.28,
            Self::Letter => 612.0,
        }
    }

    #[doc = r" The page height, in points."]
    const fn height(self) -> f32 {
        match self {
            Self::A4 => 841.89,
            Self::Letter => 792.0,
        }
    }
}

#[doc = r" Lays `document` out on pages of `paper` and writes it as one PDF file."]
#[doc = r""]
#[doc = r" The file uses only the built-in Helvetica and Helvetica-Bold fonts in `WinAnsi` encoding and"]
#[doc = r" draws only text and lines: it never holds JavaScript, actions, links, annotations, forms,"]
#[doc = r" embedded files or references outside itself. Long text wraps and tables continue across"]
#[doc = r" pages under a repeated header; nothing is truncated."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" [`PdfError::Unencodable`] when any text holds a character outside `WinAnsi`, and"]
#[doc = r" [`PdfError::TooManyPages`] when the page count overflows PDF object numbers."]
pub(crate) fn render(document: &Document, paper: Paper) -> Result<Vec<u8>, PdfError> {
    let pages = layout::pages(document, paper)?;
    write::pdf(document.title(), paper, &pages)
}
