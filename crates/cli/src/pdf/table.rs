#![doc = r" Lays out tables and label/value fields as columns of wrapped cells, continuing a table across pages under its repeated header."]

use clams_reports::document::{Field, Table};

use super::PdfError;
use super::encoding::encode;
use super::layout::{LEFT, Layout, line_height};
use super::metrics::Font;
use super::wrap;

const CELL_SIZE: f32 = 8.0;
const PADDING: f32 = 3.0;
#[doc = r" Width added to a column's natural width so rounding never wraps text that fits."]
const SLACK: f32 = 1.0;
const FIELD_LABEL_SHARE: f32 = 0.4;
const HEADER_RULE: f32 = 0.6;
const ROW_RULE: f32 = 0.2;

#[doc = r" One column's text position, wrap width and alignment."]
struct Column {
    x: f32,
    width: f32,
    alignment: Alignment,
}

#[doc = r" Where a column's lines sit: numbers against the right edge, text against the left."]
#[derive(Clone, Copy)]
enum Alignment {
    Left,
    Right,
}

#[doc = r" The lines of each cell of one row."]
type Row = Vec<Vec<Vec<u8>>>;

#[doc = r" Column widths: each column's natural width when they all fit, otherwise the available"]
#[doc = r" width shared evenly, with columns narrower than their share keeping their natural width."]
fn widths(natural: &[f32], available: f32) -> Vec<f32> {
    if natural.iter().sum::<f32>() <= available {
        return natural.to_vec();
    }
    let mut order: Vec<(usize, f32)> = natural.iter().copied().enumerate().collect();
    order.sort_by(|left, right| left.1.total_cmp(&right.1));
    let mut widths = vec![0.0; natural.len()];
    let mut remaining = available;
    let mut left: f32 = natural.iter().map(|_| 1.0).sum();
    for (index, width) in order {
        let given = width.min(remaining / left);
        if let Some(slot) = widths.get_mut(index) {
            *slot = given;
        }
        remaining -= given;
        left -= 1.0;
    }
    widths
}

fn columns(widths: &[f32], alignments: &[Alignment]) -> Vec<Column> {
    let mut x = LEFT;
    widths
        .iter()
        .zip(alignments)
        .map(|(width, alignment)| {
            let column = Column {
                x: x + PADDING,
                width: width - 2.0 * PADDING,
                alignment: *alignment,
            };
            x += width;
            column
        })
        .collect()
}

fn encoded(cells: &[String]) -> Result<Vec<Vec<u8>>, PdfError> {
    cells.iter().map(|cell| encode(cell)).collect()
}

fn natural(cells: &[Vec<u8>], fonts: &[Font]) -> impl Iterator<Item = f32> {
    cells
        .iter()
        .zip(fonts)
        .map(|(cell, font)| font.width(cell, CELL_SIZE) + 2.0 * PADDING + SLACK)
}

fn wrapped(cells: &[Vec<u8>], fonts: &[Font], columns: &[Column]) -> Row {
    cells
        .iter()
        .zip(fonts)
        .zip(columns)
        .map(|((cell, font), column)| indented_lines(cell, *font, column.width))
        .collect()
}

#[doc = r" The wrapped lines of `cell`, each keeping the cell's leading spaces, which indent account trees."]
fn indented_lines(cell: &[u8], font: Font, width: f32) -> Vec<Vec<u8>> {
    let indent = cell.iter().take_while(|byte| **byte == b' ').count();
    let (prefix, text) = cell.split_at(indent);
    wrap::lines(text, font, CELL_SIZE, width - font.width(prefix, CELL_SIZE))
        .into_iter()
        .map(|line| [prefix, &line].concat())
        .collect()
}

fn count(row: &Row) -> usize {
    row.iter().map(Vec::len).max().unwrap_or(0).max(1)
}

fn height(row: &Row) -> f32 {
    (0..count(row)).map(|_| line_height(CELL_SIZE)).sum()
}

fn draw(
    layout: &mut Layout,
    row: &Row,
    fonts: &[Font],
    columns: &[Column],
    mut on_break: impl FnMut(&mut Layout),
) {
    for index in 0..count(row) {
        if layout.ensure(line_height(CELL_SIZE)) {
            on_break(layout);
        }
        let runs = row
            .iter()
            .zip(fonts)
            .zip(columns)
            .filter_map(|((lines, font), column)| {
                lines.get(index).map(|line| {
                    let x = match column.alignment {
                        Alignment::Left => column.x,
                        Alignment::Right => column.x + column.width - font.width(line, CELL_SIZE),
                    };
                    (x, *font, line.clone())
                })
            });
        layout.line(CELL_SIZE, runs);
    }
}

#[doc = r" A laid-out grid: its columns, the font of each body column and its optional header."]
struct Grid<'grid> {
    columns: Vec<Column>,
    fonts: &'grid [Font],
    header: Option<(Row, Vec<Font>)>,
    width: f32,
}

impl Grid<'_> {
    fn header(&self, layout: &mut Layout) {
        if let Some((header, bold)) = &self.header {
            draw(layout, header, bold, &self.columns, |_| ());
            layout.rule(self.width, HEADER_RULE);
        }
    }

    fn header_height(&self) -> f32 {
        self.header
            .as_ref()
            .map_or(0.0, |(header, _)| height(header))
    }

    fn rows(&self, layout: &mut Layout, rows: &[Vec<Vec<u8>>], rule: bool) {
        let header_height = self.header_height();
        let repeat = header_height <= layout.page_room() / 2.0;
        layout.ensure(header_height + line_height(CELL_SIZE));
        self.header(layout);
        for row in rows {
            let row = wrapped(row, self.fonts, &self.columns);
            draw(layout, &row, self.fonts, &self.columns, |layout| {
                if repeat {
                    self.header(layout);
                }
            });
            if rule {
                layout.rule(self.width, ROW_RULE);
            }
        }
    }
}

#[doc = r" Lays out `table`: a bold header, then each row under a thin rule, the header repeated on"]
#[doc = r" each page the table continues onto."]
pub(super) fn table(layout: &mut Layout, table: &Table) -> Result<(), PdfError> {
    let header = encoded(&table.header)?;
    let rows = table
        .rows
        .iter()
        .map(|row| encoded(row))
        .collect::<Result<Vec<_>, _>>()?;
    let bold: Vec<Font> = header.iter().map(|_| Font::Bold).collect();
    let regular: Vec<Font> = header.iter().map(|_| Font::Regular).collect();
    let mut natural_widths: Vec<f32> = natural(&header, &bold).collect();
    for row in &rows {
        for (slot, width) in natural_widths.iter_mut().zip(natural(row, &regular)) {
            *slot = slot.max(width);
        }
    }
    let widths = widths(&natural_widths, layout.text_width());
    let alignments = (0..table.header.len())
        .map(|index| {
            if crate::table::numeric_column(&table.rows, index) {
                Alignment::Right
            } else {
                Alignment::Left
            }
        })
        .collect::<Vec<_>>();
    let columns = columns(&widths, &alignments);
    let grid = Grid {
        header: Some((wrapped(&header, &bold, &columns), bold)),
        width: widths.iter().sum(),
        columns,
        fonts: &regular,
    };
    grid.rows(layout, &rows, true);
    Ok(())
}

#[doc = r" Lays out `fields` as two columns, bold labels beside their values."]
pub(super) fn fields(layout: &mut Layout, fields: &[Field]) -> Result<(), PdfError> {
    let fonts = [Font::Bold, Font::Regular];
    let text_width = layout.text_width();
    let rows = fields
        .iter()
        .map(|field| Ok(vec![encode(&field.label)?, encode(&field.value)?]))
        .collect::<Result<Vec<_>, PdfError>>()?;
    let label = rows
        .iter()
        .filter_map(|row| natural(row, &fonts).next())
        .fold(0.0, f32::max)
        .min(text_width * FIELD_LABEL_SHARE);
    let widths = widths(&[label, text_width], text_width);
    let grid = Grid {
        columns: columns(&widths, &[Alignment::Left, Alignment::Left]),
        fonts: &fonts,
        header: None,
        width: text_width,
    };
    grid.rows(layout, &rows, false);
    Ok(())
}
