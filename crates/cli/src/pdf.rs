#![doc = r" Renders a report document to PDF: text, table rules and page breaks in embedded, subset Noto Sans fonts, with no scripts, links, annotations, forms, attachments or external references."]

mod embed;
mod font;
mod layout;
mod table;
mod wrap;
mod write;

use std::fmt;

use clams_reports::document::Document;

#[doc = r" Why a document could not be rendered to PDF."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PdfError {
    #[doc = r" A text holds a character the embedded Noto Sans fonts have no glyph for."]
    Unencodable(char),
    #[doc = r" An embedded font could not be read or subset; the build is broken, not the report."]
    EmbeddedFont {
        #[doc = r" The font's PostScript name."]
        font: &'static str,
        #[doc = r" What the font reader reported."]
        reason: String,
    },
    #[doc = r" The document needs more pages than a PDF object number can count."]
    TooManyPages,
}

impl fmt::Display for PdfError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unencodable(character) => write!(
                formatter,
                "the report holds the character U+{:04X}, which the PDF's embedded Noto Sans font has no glyph for; a report PDF may use Latin, Greek and Cyrillic letters, digits, punctuation and currency symbols, so export this report as CSV or JSON instead",
                u32::from(*character)
            ),
            Self::EmbeddedFont { font, reason } => write!(
                formatter,
                "the PDF font {font} built into clams-cli is unusable ({reason}); reinstall clams-cli"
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
#[doc = r" The file embeds Noto Sans Regular and Bold, subset to the glyphs the document uses with a"]
#[doc = r" `ToUnicode` map so its text can be searched and copied, and draws only text and lines: it"]
#[doc = r" never holds JavaScript, actions, links, annotations, forms,"]
#[doc = r" embedded files or references outside itself. Long text wraps and tables continue across"]
#[doc = r" pages under a repeated header; nothing is truncated."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" [`PdfError::Unencodable`] when any text holds a character the fonts have no glyph for,"]
#[doc = r" [`PdfError::TooManyPages`] when the page count overflows PDF object numbers, and"]
#[doc = r" [`PdfError::EmbeddedFont`] when the built-in fonts cannot be read or subset."]
pub(crate) fn render(document: &Document, paper: Paper) -> Result<Vec<u8>, PdfError> {
    let faces = font::Faces::parse()?;
    let pages = layout::pages(document, paper, &faces)?;
    write::pdf(document.title(), paper, &pages, &faces)
}
