#![doc = r" Breaks `WinAnsi` text into lines that fit a width: at spaces where it can, and inside a word only when the word alone is wider than the line."]

use std::mem;

use super::metrics::Font;

#[doc = r" A line being filled and its width so far."]
struct Line {
    bytes: Vec<u8>,
    width: f32,
}

#[doc = r" Lines of `text` in `font` at `size` points, none wider than `width` unless one glyph is."]
#[doc = r" Runs of spaces collapse to one; empty text has no lines."]
pub(super) fn lines(text: &[u8], font: Font, size: f32, width: f32) -> Vec<Vec<u8>> {
    let space = font.width(b" ", size);
    let mut lines = Vec::new();
    let mut line = Line {
        bytes: Vec::new(),
        width: 0.0,
    };
    for word in text
        .split(|byte| *byte == b' ')
        .filter(|word| !word.is_empty())
    {
        let word_width = font.width(word, size);
        if line.bytes.is_empty() && word_width <= width {
            line.bytes.extend_from_slice(word);
            line.width = word_width;
            continue;
        }
        if !line.bytes.is_empty() && line.width + space + word_width <= width {
            line.bytes.push(b' ');
            line.bytes.extend_from_slice(word);
            line.width += space + word_width;
            continue;
        }
        if !line.bytes.is_empty() {
            lines.push(mem::take(&mut line.bytes));
            line.width = 0.0;
        }
        for byte in word {
            let glyph = font.width(&[*byte], size);
            if !line.bytes.is_empty() && line.width + glyph > width {
                lines.push(mem::take(&mut line.bytes));
                line.width = 0.0;
            }
            line.bytes.push(*byte);
            line.width += glyph;
        }
    }
    if !line.bytes.is_empty() {
        lines.push(line.bytes);
    }
    lines
}
