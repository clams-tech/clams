#![doc = r" Plain-text table layout: aligned columns that wrap text to the terminal width, or tab-separated columns with `--plain`."]

mod wrap;

use crate::presentation::{columns, plain};

#[doc = r" Spaces between aligned columns."]
const GAP: usize = 2;
#[doc = r" Most words a cell may hold and still never wrap, so times, amounts with units and short labels stay on one line."]
const MAX_UNBROKEN_WORDS: usize = 3;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Align {
    Left,
    Right,
}

#[doc = r" Whether number columns align right, as in tables, or every column aligns left, as in fields."]
#[derive(Clone, Copy)]
enum Numbers {
    AlignRight,
    AlignLeft,
}

struct Column {
    width: usize,
    #[doc = r" The longest word in the column, which is never broken."]
    narrowest: usize,
    align: Align,
}

#[doc = r" How a table's or fields block's cells are laid out as text lines: measured aligned columns,"]
#[doc = r" or tab-separated cells with `--plain`."]
pub(crate) struct Layout(Kind);

enum Kind {
    Tabs(usize),
    Aligned(Vec<Column>),
}

impl Layout {
    #[doc = r" The layout of a table of `headers` and `rows`, with number columns aligned right."]
    pub(crate) fn table(headers: &[impl AsRef<str>], rows: &[Vec<String>]) -> Self {
        let headers = headers.iter().map(AsRef::as_ref).collect::<Vec<_>>();
        Self::new(Some(&headers), rows, Numbers::AlignRight)
    }

    #[doc = r" The layout of label/value `rows` with the values aligned in one column."]
    pub(crate) fn fields(rows: &[Vec<String>]) -> Self {
        Self::new(None, rows, Numbers::AlignLeft)
    }

    fn new(headers: Option<&[&str]>, rows: &[Vec<String>], numbers: Numbers) -> Self {
        let count =
            headers.map_or_else(|| rows.iter().map(Vec::len).max().unwrap_or(0), <[_]>::len);
        if plain() {
            return Self(Kind::Tabs(count));
        }
        let mut measured = measure(headers, rows, count, numbers);
        if let Some(limit) = columns() {
            fit(&mut measured, limit);
        }
        Self(Kind::Aligned(measured))
    }

    #[doc = r" The text lines of one row of `cells`: one with `--plain`, else as many as its wrapped cells need."]
    pub(crate) fn lines(&self, cells: &[impl AsRef<str>]) -> Vec<String> {
        match &self.0 {
            Kind::Tabs(count) => vec![tab_row(cells, *count)],
            Kind::Aligned(columns) => aligned_row(cells, columns),
        }
    }
}

#[doc = r" A table of `headers` and `rows`, with number columns aligned right and mixed decimals padded consistently."]
pub(crate) fn render(headers: &[impl AsRef<str>], rows: &[Vec<String>]) -> String {
    if headers.is_empty() {
        return String::new();
    }
    if plain() {
        let layout = Layout::table(headers, rows);
        let mut lines = layout.lines(headers);
        lines.extend(rows.iter().flat_map(|row| layout.lines(row)));
        return lines.join("\n");
    }
    let normalized = align_numeric_decimals(headers.len(), rows);
    let layout = Layout::table(headers, &normalized);
    let mut lines = layout.lines(headers);
    lines.extend(normalized.iter().flat_map(|row| layout.lines(row)));
    lines.join("\n")
}

#[doc = r" A listing's table, or `empty` when it has no rows; `--plain` keeps the header so scripts"]
#[doc = r" always receive the same columns."]
pub(crate) fn listing(headers: &[impl AsRef<str>], rows: &[Vec<String>], empty: &str) -> String {
    if rows.is_empty() && !plain() {
        empty.to_owned()
    } else {
        render(headers, rows)
    }
}

#[doc = r" Label/value lines with the values aligned in one column."]
pub(crate) fn fields(rows: &[Vec<String>]) -> String {
    let layout = Layout::fields(rows);
    rows.iter()
        .flat_map(|row| layout.lines(row))
        .collect::<Vec<_>>()
        .join("\n")
}

#[doc = r" Wraps running text to the terminal width; with `--plain` or no known width it stays one line."]
pub(crate) fn paragraph(text: &str) -> String {
    match columns() {
        Some(width) if !plain() => wrap::lines(text, width).join("\n"),
        Some(_) | None => text.to_owned(),
    }
}

fn tab_row(cells: &[impl AsRef<str>], count: usize) -> String {
    (0..count)
        .map(|index| cells.get(index).map_or("", AsRef::as_ref))
        .collect::<Vec<_>>()
        .join("\t")
}

fn measure(
    headers: Option<&[&str]>,
    rows: &[Vec<String>],
    count: usize,
    numbers: Numbers,
) -> Vec<Column> {
    (0..count)
        .map(|index| {
            let cells = rows
                .iter()
                .filter_map(|row| row.get(index))
                .map(String::as_str);
            let heading = headers
                .and_then(|headers| headers.get(index))
                .map_or(0, |heading| width(heading));
            let widest = cells.clone().map(width).fold(heading, usize::max);
            let narrowest = headers
                .and_then(|headers| headers.get(index))
                .into_iter()
                .copied()
                .chain(cells.clone())
                .map(unbroken_width)
                .max()
                .unwrap_or(0);
            let align = match numbers {
                Numbers::AlignRight if numeric_column(rows, index) => Align::Right,
                Numbers::AlignRight | Numbers::AlignLeft => Align::Left,
            };
            Column {
                width: widest,
                narrowest,
                align,
            }
        })
        .collect()
}

#[doc = r" Narrows the widest text columns one character at a time until the table fits `limit`."]
#[doc = r" A column never narrows below its longest word, so a table of long words overflows instead."]
fn fit(columns: &mut [Column], limit: usize) {
    let gaps = columns.len().saturating_sub(1).saturating_mul(GAP);
    let mut total = columns
        .iter()
        .map(|column| column.width)
        .fold(gaps, usize::saturating_add);
    while total > limit {
        let widest = columns
            .iter_mut()
            .filter(|column| column.align == Align::Left && column.width > column.narrowest)
            .max_by_key(|column| column.width);
        let Some(column) = widest else {
            return;
        };
        column.width = column.width.saturating_sub(1);
        total = total.saturating_sub(1);
    }
}

fn aligned_row(cells: &[impl AsRef<str>], columns: &[Column]) -> Vec<String> {
    let wrapped = columns
        .iter()
        .enumerate()
        .map(|(index, column)| {
            let text = cells.get(index).map_or("", AsRef::as_ref);
            if width(text) > column.width {
                wrap::lines(text, column.width)
            } else {
                vec![text.to_owned()]
            }
        })
        .collect::<Vec<_>>();
    let height = wrapped.iter().map(Vec::len).max().unwrap_or(1);
    let mut lines = Vec::with_capacity(height);
    for line in 0..height {
        let mut output = String::new();
        for (index, (column, cell)) in columns.iter().zip(&wrapped).enumerate() {
            if index > 0 {
                output.extend(std::iter::repeat_n(' ', GAP));
            }
            let text = cell.get(line).map_or("", String::as_str);
            let padding = column.width.saturating_sub(width(text));
            match column.align {
                Align::Left => {
                    output.push_str(text);
                    output.extend(std::iter::repeat_n(' ', padding));
                }
                Align::Right => {
                    output.extend(std::iter::repeat_n(' ', padding));
                    output.push_str(text);
                }
            }
        }
        lines.push(output.trim_end().to_owned());
    }
    lines
}

#[doc = r" The narrowest a cell can wrap to: all of it when it is a few words, else its indent and longest word."]
fn unbroken_width(cell: &str) -> usize {
    let text = cell.trim_start_matches(' ');
    let words = text.split(' ').filter(|word| !word.is_empty());
    if words.clone().count() <= MAX_UNBROKEN_WORDS {
        width(cell)
    } else {
        let indent = width(cell).saturating_sub(width(text));
        words.map(width).max().unwrap_or(0).saturating_add(indent)
    }
}

fn width(text: &str) -> usize {
    text.chars().count()
}

#[doc = r" Whether column `index` of `rows` holds numbers, which align right: every filled cell is one,"]
#[doc = r" and at least one cell is filled."]
pub(crate) fn numeric_column(rows: &[Vec<String>], index: usize) -> bool {
    let mut filled = rows
        .iter()
        .filter_map(|row| row.get(index))
        .filter(|cell| !cell.is_empty())
        .peekable();
    filled.peek().is_some() && filled.all(|cell| is_number(cell))
}

#[doc = r" A number with optional sign, digit grouping, decimals or percent, optionally followed by one unit word such as `USD` or `sat`."]
fn is_number(cell: &str) -> bool {
    let (number, unit) = cell.split_once(' ').unwrap_or((cell, ""));
    if unit.contains(' ') {
        return false;
    }
    let unsigned = number.strip_prefix(['-', '+']).unwrap_or(number);
    let digits = unsigned.strip_suffix('%').unwrap_or(unsigned);
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    whole.chars().any(|character| character.is_ascii_digit())
        && whole
            .chars()
            .all(|character| character.is_ascii_digit() || character == ',')
        && fraction.chars().all(|character| character.is_ascii_digit())
}

fn align_numeric_decimals(column_count: usize, rows: &[Vec<String>]) -> Vec<Vec<String>> {
    let mut out = rows.to_vec();
    for col in 0..column_count {
        if !numeric_column(&out, col) {
            continue;
        }
        let Some(max_places) = mixed_decimal_places(&out, col) else {
            continue;
        };
        for row in &mut out {
            if let Some(cell) = row.get_mut(col) {
                *cell = pad_decimal_cell(cell, max_places);
            }
        }
    }
    out
}

fn mixed_decimal_places(rows: &[Vec<String>], col: usize) -> Option<usize> {
    let mut min_places = usize::MAX;
    let mut max_places = 0_usize;
    let mut shared_unit: Option<&str> = None;
    for row in rows {
        let Some(cell) = row.get(col).filter(|cell| !cell.is_empty()) else {
            continue;
        };
        let (number, unit) = cell.split_once(' ').unwrap_or((cell, ""));
        if number.ends_with('%') {
            return None;
        }
        if let Some(prev) = shared_unit {
            if prev != unit {
                return None;
            }
        } else {
            shared_unit = Some(unit);
        }
        let places = number.split_once('.').map_or(0, |(_, frac)| frac.len());
        min_places = min_places.min(places);
        max_places = max_places.max(places);
    }
    (max_places > 0 && min_places < max_places).then_some(max_places)
}

fn pad_decimal_cell(cell: &str, target: usize) -> String {
    if cell.is_empty() {
        return String::new();
    }
    let (number, unit) = cell.split_once(' ').unwrap_or((cell, ""));
    let padded = match number.split_once('.') {
        Some((_, frac)) if frac.len() >= target => number.to_owned(),
        Some((_, frac)) => {
            let extra = target.saturating_sub(frac.len());
            format!("{number}{}", "0".repeat(extra))
        }
        None => format!("{number}.{}", "0".repeat(target)),
    };
    if unit.is_empty() {
        padded
    } else {
        format!("{padded} {unit}")
    }
}
