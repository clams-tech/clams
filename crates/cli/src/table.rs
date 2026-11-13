#![doc = r" Plain-text table layout."]

use crate::presentation::{columns, plain};

#[derive(Clone, Copy)]
enum Layout {
    Aligned,
    Tabs,
}

pub(crate) fn render(headers: &[&str], rows: &[Vec<String>]) -> String {
    if headers.is_empty() {
        return String::new();
    }
    let widths = measure(headers, rows);
    let layout = layout_for(&widths);
    let mut output = String::new();
    append_row(&mut output, headers, &widths, layout);
    for row in rows {
        output.push('\n');
        append_row(&mut output, row, &widths, layout);
    }
    output
}

fn measure(headers: &[&str], rows: &[Vec<String>]) -> Vec<usize> {
    let mut widths = headers
        .iter()
        .map(|header| header.chars().count())
        .collect::<Vec<_>>();
    for row in rows {
        for (width, cell) in widths.iter_mut().zip(row) {
            *width = (*width).max(cell.chars().count());
        }
    }
    widths
}

fn layout_for(widths: &[usize]) -> Layout {
    if plain() {
        return Layout::Tabs;
    }
    let Some(columns) = columns() else {
        return Layout::Aligned;
    };
    let gaps = widths.len().saturating_sub(1).saturating_mul(2);
    let width = widths.iter().copied().fold(gaps, usize::saturating_add);
    if width > columns {
        Layout::Tabs
    } else {
        Layout::Aligned
    }
}

fn append_row(output: &mut String, cells: &[impl AsRef<str>], widths: &[usize], layout: Layout) {
    for (index, width) in widths.iter().enumerate() {
        if index > 0 {
            match layout {
                Layout::Aligned => output.push_str("  "),
                Layout::Tabs => output.push('\t'),
            }
        }
        let text = cells.get(index).map_or("", AsRef::as_ref);
        output.push_str(text);
        if matches!(layout, Layout::Aligned) && index.saturating_add(1) < widths.len() {
            output.extend(std::iter::repeat_n(
                ' ',
                width.saturating_sub(text.chars().count()),
            ));
        }
    }
}
