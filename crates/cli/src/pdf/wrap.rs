#![doc = r" Breaks text into lines that fit a width: at spaces where it can, and inside a word only when the word alone is wider than the line."]

use std::mem;

use super::font::Font;

#[doc = r" A line being filled and its width so far."]
struct Line {
    text: String,
    width: f32,
}

#[doc = r" Lines of `text` in `font` at `size` points, none wider than `width` unless one glyph is."]
#[doc = r" Runs of spaces collapse to one; empty text has no lines."]
pub(super) fn lines(text: &str, font: Font<'_>, size: f32, width: f32) -> Vec<String> {
    let space = font.width(" ", size);
    let mut lines = Vec::new();
    let mut line = Line {
        text: String::new(),
        width: 0.0,
    };
    for word in text.split(' ').filter(|word| !word.is_empty()) {
        let word_width = font.width(word, size);
        if line.text.is_empty() && word_width <= width {
            line.text.push_str(word);
            line.width = word_width;
            continue;
        }
        if !line.text.is_empty() && line.width + space + word_width <= width {
            line.text.push(' ');
            line.text.push_str(word);
            line.width += space + word_width;
            continue;
        }
        if !line.text.is_empty() {
            lines.push(mem::take(&mut line.text));
            line.width = 0.0;
        }
        for character in word.chars() {
            let glyph = font.width(character.encode_utf8(&mut [0; 4]), size);
            if !line.text.is_empty() && line.width + glyph > width {
                lines.push(mem::take(&mut line.text));
                line.width = 0.0;
            }
            line.text.push(character);
            line.width += glyph;
        }
    }
    if !line.text.is_empty() {
        lines.push(line.text);
    }
    lines
}
