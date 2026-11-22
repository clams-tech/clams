#![doc = r" Breaks text into lines of at most a number of characters: at spaces where it can, inside a word only when the word alone is wider than the line, and keeping the text's indent on every line."]

use std::mem;

#[doc = r" Lines of `text`, none longer than `width` characters, each starting with the text's leading spaces,"]
#[doc = r" which indent account trees; other runs of spaces collapse to one."]
#[doc = r" Text with no words is one empty line, so every cell keeps a line."]
pub(super) fn lines(text: &str, width: usize) -> Vec<String> {
    let words = text.trim_start_matches(' ');
    let indent = " ".repeat(text.len().saturating_sub(words.len()));
    let width = width.saturating_sub(indent.len());
    unindented(words, width)
        .into_iter()
        .map(|line| format!("{indent}{line}"))
        .collect()
}

fn unindented(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut lines = Vec::new();
    let mut line = String::new();
    let mut line_width = 0_usize;
    for word in text.split(' ').filter(|word| !word.is_empty()) {
        let word_width = word.chars().count();
        if line_width > 0 && line_width.saturating_add(1).saturating_add(word_width) <= width {
            line.push(' ');
            line.push_str(word);
            line_width = line_width.saturating_add(1).saturating_add(word_width);
            continue;
        }
        if line_width > 0 {
            lines.push(mem::take(&mut line));
            line_width = 0;
        }
        for character in word.chars() {
            if line_width == width {
                lines.push(mem::take(&mut line));
                line_width = 0;
            }
            line.push(character);
            line_width = line_width.saturating_add(1);
        }
    }
    if !line.is_empty() || lines.is_empty() {
        lines.push(line);
    }
    lines
}
