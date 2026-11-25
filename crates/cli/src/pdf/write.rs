#![doc = r" Writes laid-out pages as a PDF: a catalog, a page tree, the two embedded fonts and one content stream of text and rules per page, and nothing else."]

use pdf_writer::{Content, Finish, Name, Pdf, Rect, Ref, Str, TextStr};

use super::embed::{self, Codes, FontRefs};
use super::font::{Faces, Style};
use super::layout::{Op, Page};
use super::{Paper, PdfError};

const CATALOG: Ref = Ref::new(1);
const PAGE_TREE: Ref = Ref::new(2);
const INFO: Ref = Ref::new(3);
const TO_UNICODE: Ref = Ref::new(4);
const REGULAR: FontRefs = FontRefs {
    font: Ref::new(5),
    cid: Ref::new(6),
    descriptor: Ref::new(7),
    file: Ref::new(8),
    glyph_map: Ref::new(9),
};
const BOLD: FontRefs = FontRefs {
    font: Ref::new(10),
    cid: Ref::new(11),
    descriptor: Ref::new(12),
    file: Ref::new(13),
    glyph_map: Ref::new(14),
};
const FIRST_PAGE: i32 = 15;

const fn refs(style: Style) -> FontRefs {
    match style {
        Style::Regular => REGULAR,
        Style::Bold => BOLD,
    }
}

#[doc = r" The name page resources give the font of `style`."]
const fn resource(style: Style) -> Name<'static> {
    match style {
        Style::Regular => Name(b"F1"),
        Style::Bold => Name(b"F2"),
    }
}

fn content(page: &Page, codes: &Codes) -> Vec<u8> {
    let mut content = Content::new();
    for op in &page.ops {
        match op {
            Op::Text {
                style,
                size,
                x,
                y,
                text,
            } => {
                content
                    .begin_text()
                    .set_font(resource(*style), *size)
                    .next_line(*x, *y)
                    .show(Str(&codes.encode(text)))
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
pub(super) fn pdf(
    title: &str,
    paper: Paper,
    pages: &[Page],
    faces: &Faces,
) -> Result<Vec<u8>, PdfError> {
    let numbers = numbers(pages.len())?;
    let count = i32::try_from(pages.len()).or(Err(PdfError::TooManyPages))?;
    let codes = Codes::new(pages);
    let mut pdf = Pdf::new();
    pdf.catalog(CATALOG).pages(PAGE_TREE);
    pdf.pages(PAGE_TREE)
        .kids(numbers.iter().map(|(page, _)| *page))
        .count(count);
    for style in Style::ALL {
        embed::font(
            &mut pdf,
            refs(style),
            TO_UNICODE,
            pages,
            &codes,
            faces,
            style,
        )?;
    }
    pdf.cmap(TO_UNICODE, &codes.to_unicode());
    pdf.document_info(INFO).title(TextStr(title));
    for (page, (reference, stream)) in pages.iter().zip(&numbers) {
        let mut object = pdf.page(*reference);
        object
            .media_box(Rect::new(0.0, 0.0, paper.width(), paper.height()))
            .parent(PAGE_TREE)
            .contents(*stream);
        let mut resources = object.resources();
        let mut fonts = resources.fonts();
        for style in Style::ALL {
            fonts.pair(resource(style), refs(style).font);
        }
        fonts.finish();
        resources.finish();
        object.finish();
        pdf.stream(*stream, &content(page, &codes));
    }
    Ok(pdf.finish())
}
