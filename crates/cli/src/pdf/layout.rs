#![doc = r" Lays a report document out on numbered pages of its paper size as positioned text runs and rules, breaking a page when the next line does not fit."]

use std::mem;

use clams_reports::document::{Block, Document};

use super::font::{Faces, Font, Style};
use super::table;
use super::wrap;
use super::{Paper, PdfError};

const MARGIN: f32 = 48.0;
#[doc = r" The left edge of the text area."]
pub(super) const LEFT: f32 = MARGIN;
const FOOTER: f32 = MARGIN - 20.0;
const BOTTOM: f32 = MARGIN;
const LEADING: f32 = 1.3;
const TITLE_SIZE: f32 = 16.0;
const SECTION_SIZE: f32 = 13.0;
const HEADING_SIZE: f32 = 11.0;
const BODY_SIZE: f32 = 9.5;
const FOOTER_SIZE: f32 = 8.0;

#[doc = r" One drawing operation on a page."]
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Op {
    #[doc = r" A run of text, every character of which the style's face can show, with its baseline"]
    #[doc = r" starting at `x`, `y`."]
    Text {
        style: Style,
        size: f32,
        x: f32,
        y: f32,
        text: String,
    },
    #[doc = r" A horizontal rule from `from` to `to` at height `y`, `weight` points thick."]
    Rule {
        from: f32,
        to: f32,
        y: f32,
        weight: f32,
    },
}

#[doc = r" The operations of one page, in drawing order."]
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Page {
    pub(super) ops: Vec<Op>,
}

#[doc = r" Pages laid out so far and the cursor on the current one."]
pub(super) struct Layout<'faces> {
    faces: &'faces Faces,
    paper: Paper,
    pages: Vec<Page>,
    page: Page,
    y: f32,
}

#[doc = r" The height of one line of text at `size` points."]
pub(super) fn line_height(size: f32) -> f32 {
    size * LEADING
}

impl<'faces> Layout<'faces> {
    #[doc = r" The font text of `style` is measured with."]
    pub(super) const fn font(&self, style: Style) -> Font<'faces> {
        self.faces.font(style)
    }

    #[doc = r" The width of the text area."]
    pub(super) fn text_width(&self) -> f32 {
        self.paper.width() - 2.0 * MARGIN
    }

    fn top(&self) -> f32 {
        self.paper.height() - MARGIN
    }

    #[doc = r" The height a page offers between its margins."]
    pub(super) fn page_room(&self) -> f32 {
        self.top() - BOTTOM
    }

    #[doc = r" Starts a new page unless `height` fits below the cursor or the page is still empty."]
    #[doc = r" Returns whether it started one."]
    pub(super) fn ensure(&mut self, height: f32) -> bool {
        if self.y - height >= BOTTOM || self.page.ops.is_empty() {
            return false;
        }
        self.pages.push(mem::take(&mut self.page));
        self.y = self.top();
        true
    }

    #[doc = r" Places `runs`, each an x position, font and checked text, on one line at `size` points."]
    pub(super) fn line<'run>(
        &mut self,
        size: f32,
        runs: impl IntoIterator<Item = (f32, Font<'run>, String)>,
    ) {
        let y = self.y - size;
        self.page
            .ops
            .extend(runs.into_iter().map(|(x, font, text)| Op::Text {
                style: font.style(),
                size,
                x,
                y,
                text,
            }));
        self.y -= line_height(size);
    }

    #[doc = r" Draws a rule across `width` points from the left edge, just below the cursor."]
    pub(super) fn rule(&mut self, width: f32, weight: f32) {
        self.page.ops.push(Op::Rule {
            from: LEFT,
            to: LEFT + width,
            y: self.y - 1.5,
            weight,
        });
        self.y -= 3.0;
    }

    fn gap(&mut self, height: f32) {
        self.y -= height;
    }

    fn text(&mut self, text: &str, style: Style, size: f32) -> Result<(), PdfError> {
        let font = self.font(style);
        for line in wrap::lines(font.check(text)?, font, size, self.text_width()) {
            self.ensure(line_height(size));
            self.line(size, [(LEFT, font, line)]);
        }
        Ok(())
    }

    fn heading(&mut self, text: &str, size: f32) -> Result<(), PdfError> {
        self.ensure(line_height(size) + 3.0 * line_height(BODY_SIZE));
        self.text(text, Style::Bold, size)
    }

    fn block(&mut self, block: &Block) -> Result<(), PdfError> {
        match block {
            Block::Heading(text) => self.heading(text, HEADING_SIZE),
            Block::Paragraph(text) => self.text(text, Style::Regular, BODY_SIZE),
            Block::Fields(fields) => table::fields(self, fields),
            Block::Table(grid) => table::table(self, grid),
            _ => Ok(()),
        }
    }

    fn finish(mut self) -> Vec<Page> {
        let right = LEFT + self.text_width();
        let font = self.font(Style::Regular);
        self.pages.push(self.page);
        let total = self.pages.len();
        for (number, page) in (1_usize..).zip(&mut self.pages) {
            let footer = format!("Page {number} of {total}");
            let x = right - font.width(&footer, FOOTER_SIZE);
            page.ops.push(Op::Text {
                style: Style::Regular,
                size: FOOTER_SIZE,
                x,
                y: FOOTER,
                text: footer,
            });
        }
        self.pages
    }
}

#[doc = r" Lays `document` out on `paper`: its title, then each section's heading and blocks in order."]
pub(super) fn pages(
    document: &Document,
    paper: Paper,
    faces: &Faces,
) -> Result<Vec<Page>, PdfError> {
    let mut layout = Layout {
        faces,
        paper,
        pages: Vec::new(),
        page: Page::default(),
        y: paper.height() - MARGIN,
    };
    layout.heading(document.title(), TITLE_SIZE)?;
    for section in document.sections() {
        layout.gap(BODY_SIZE);
        layout.heading(&section.heading, SECTION_SIZE)?;
        for block in &section.blocks {
            layout.gap(BODY_SIZE / 2.0);
            layout.block(block)?;
        }
    }
    Ok(layout.finish())
}
