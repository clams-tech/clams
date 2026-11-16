#![doc = r" Writes laid-out pages as a PDF: a catalog, a page tree, the two standard fonts and one content stream of text and rules per page, and nothing else."]

use pdf_writer::{Content, Finish, Pdf, Rect, Ref, Str, TextStr};

use super::layout::{Op, Page};
use super::metrics::Font;
use super::{Paper, PdfError};

const CATALOG: Ref = Ref::new(1);
const PAGE_TREE: Ref = Ref::new(2);
const REGULAR: Ref = Ref::new(3);
const BOLD: Ref = Ref::new(4);
const INFO: Ref = Ref::new(5);
const FIRST_PAGE: i32 = 6;

fn content(page: &Page) -> Vec<u8> {
    let mut content = Content::new();
    for op in &page.ops {
        match op {
            Op::Text {
                font,
                size,
                x,
                y,
                bytes,
            } => {
                content
                    .begin_text()
                    .set_font(font.resource(), *size)
                    .next_line(*x, *y)
                    .show(Str(bytes))
                    .end_text();
            }
            Op::Rule {
                from,
                to,
                y,
                weight,
            } => {
                content
                    .set_line_width(*weight)
                    .move_to(*from, *y)
                    .line_to(*to, *y)
                    .stroke();
            }
        }
    }
    content.finish().into_vec()
}

#[doc = r" The page and content-stream object numbers of each page."]
fn numbers(count: usize) -> Result<Vec<(Ref, Ref)>, PdfError> {
    let mut next = FIRST_PAGE;
    let mut numbers = Vec::with_capacity(count);
    for _ in 0..count {
        let page = next;
        let stream = page.checked_add(1).ok_or(PdfError::TooManyPages)?;
        next = stream.checked_add(1).ok_or(PdfError::TooManyPages)?;
        numbers.push((Ref::new(page), Ref::new(stream)));
    }
    Ok(numbers)
}

#[doc = r" The PDF file of `pages` on `paper`, titled `title` in its document information."]
pub(super) fn pdf(title: &str, paper: Paper, pages: &[Page]) -> Result<Vec<u8>, PdfError> {
    let numbers = numbers(pages.len())?;
    let count = i32::try_from(pages.len()).or(Err(PdfError::TooManyPages))?;
    let mut pdf = Pdf::new();
    pdf.catalog(CATALOG).pages(PAGE_TREE);
    pdf.pages(PAGE_TREE)
        .kids(numbers.iter().map(|(page, _)| *page))
        .count(count);
    for (reference, font) in [(REGULAR, Font::Regular), (BOLD, Font::Bold)] {
        pdf.type1_font(reference)
            .base_font(font.base_font())
            .encoding_predefined(pdf_writer::Name(b"WinAnsiEncoding"));
    }
    pdf.document_info(INFO).title(TextStr(title));
    for (page, (reference, stream)) in pages.iter().zip(&numbers) {
        let mut object = pdf.page(*reference);
        object
            .media_box(Rect::new(0.0, 0.0, paper.width(), paper.height()))
            .parent(PAGE_TREE)
            .contents(*stream);
        object
            .resources()
            .fonts()
            .pair(Font::Regular.resource(), REGULAR)
            .pair(Font::Bold.resource(), BOLD);
        object.finish();
        pdf.stream(*stream, &content(page));
    }
    Ok(pdf.finish())
}
