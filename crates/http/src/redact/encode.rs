#![doc = r" Secret encoding and decoding helpers for HTTP redaction."]

use std::collections::BTreeSet;

const HEX_UPPER: [u8; 16] = *b"0123456789ABCDEF";
const HEX_LOWER: [u8; 16] = *b"0123456789abcdef";
const BASE64_STANDARD: [u8; 64] =
    *b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

#[derive(Clone, Copy)]
enum HexCase {
    Upper,
    Lower,
}

#[derive(Clone, Copy)]
enum PercentStyle {
    Rfc3986,
    Rfc3986PlusSpace,
    FormUrlEncoded,
}

#[derive(Clone, Copy)]
enum SlashEscape {
    Plain,
    Escaped,
}

#[derive(Clone, Copy)]
enum PlusHandling {
    Literal,
    Space,
}

pub(super) fn insert_encoded_variants(raw: &str, unique: &mut BTreeSet<String>) {
    for style in [
        PercentStyle::Rfc3986,
        PercentStyle::Rfc3986PlusSpace,
        PercentStyle::FormUrlEncoded,
    ] {
        for case in [HexCase::Upper, HexCase::Lower] {
            unique.insert(percent_encode(raw, style, case));
        }
    }
    for slash in [SlashEscape::Plain, SlashEscape::Escaped] {
        unique.insert(json_escape(raw, slash));
    }
}

pub(super) fn percent_decode(input: &str) -> Option<String> {
    percent_decode_with(input, PlusHandling::Literal)
}

pub(super) fn form_decode(input: &str) -> Option<String> {
    percent_decode_with(input, PlusHandling::Space)
}

pub(super) fn base64_encode(input: &[u8]) -> String {
    let mut out = String::with_capacity(input.len().div_ceil(3).saturating_mul(4));
    for chunk in input.chunks(3) {
        let [b0, b1, b2] = match *chunk {
            [b0, b1, b2] => [b0, b1, b2],
            [b0, b1] => [b0, b1, 0],
            [b0] => [b0, 0, 0],
            _ => continue,
        };
        out.push(base64_char(b0 >> 2));
        out.push(base64_char(((b0 & 0x03) << 4) | (b1 >> 4)));
        if chunk.len() > 1 {
            out.push(base64_char(((b1 & 0x0f) << 2) | (b2 >> 6)));
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(base64_char(b2 & 0x3f));
        } else {
            out.push('=');
        }
    }
    out
}

pub(super) fn base64_decode(input: &str) -> Option<Vec<u8>> {
    let bytes = input.as_bytes();
    let stripped = strip_base64_padding(bytes)?;
    if stripped.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(stripped.len().div_ceil(4).saturating_mul(3));
    for chunk in stripped.chunks(4) {
        decode_base64_chunk(chunk, &mut out)?;
    }
    Some(out)
}

fn strip_base64_padding(bytes: &[u8]) -> Option<&[u8]> {
    let stripped = bytes
        .strip_suffix(b"==")
        .or_else(|| bytes.strip_suffix(b"="));
    match stripped {
        Some(rest) if bytes.len().is_multiple_of(4) => Some(rest),
        Some(_) => None,
        None => Some(bytes),
    }
}

fn decode_base64_chunk(chunk: &[u8], out: &mut Vec<u8>) -> Option<()> {
    let mut vals = [0_u8; 4];
    for (slot, &byte) in vals.iter_mut().zip(chunk) {
        *slot = base64_value(byte)?;
    }
    let [v0, v1, v2, v3] = vals;
    if chunk.len() < 2 {
        return None;
    }
    out.push((v0 << 2) | (v1 >> 4));
    if chunk.len() > 2 {
        out.push((v1 << 4) | (v2 >> 2));
    }
    if chunk.len() > 3 {
        out.push((v2 << 6) | v3);
    }
    Some(())
}

const fn base64_value(byte: u8) -> Option<u8> {
    match byte {
        b'A'..=b'Z' => Some(byte.saturating_sub(b'A')),
        b'a'..=b'z' => Some(byte.saturating_sub(b'a').saturating_add(26)),
        b'0'..=b'9' => Some(byte.saturating_sub(b'0').saturating_add(52)),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

fn percent_encode(input: &str, style: PercentStyle, case: HexCase) -> String {
    let table = match case {
        HexCase::Upper => &HEX_UPPER,
        HexCase::Lower => &HEX_LOWER,
    };
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        if byte == b' '
            && matches!(
                style,
                PercentStyle::Rfc3986PlusSpace | PercentStyle::FormUrlEncoded
            )
        {
            out.push('+');
        } else if is_percent_unreserved(byte, style) {
            out.push(char::from(byte));
        } else {
            out.push('%');
            out.push(hex_char(byte >> 4, table));
            out.push(hex_char(byte & 0x0f, table));
        }
    }
    out
}

const fn is_percent_unreserved(byte: u8, style: PercentStyle) -> bool {
    match style {
        PercentStyle::Rfc3986 | PercentStyle::Rfc3986PlusSpace => {
            byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~')
        }
        PercentStyle::FormUrlEncoded => {
            byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'*')
        }
    }
}

fn json_escape(input: &str, slash: SlashEscape) -> String {
    let mut out = String::with_capacity(input.len());
    for character in input.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '/' if matches!(slash, SlashEscape::Escaped) => out.push_str("\\/"),
            '\x08' => out.push_str("\\b"),
            '\x0c' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            control if u32::from(control) < 0x20 => {
                let code = u8::try_from(u32::from(control)).unwrap_or(0);
                out.push_str("\\u00");
                out.push(hex_char(code >> 4, &HEX_LOWER));
                out.push(hex_char(code & 0x0f, &HEX_LOWER));
            }
            other => out.push(other),
        }
    }
    out
}

fn percent_decode_with(input: &str, plus: PlusHandling) -> Option<String> {
    let replace_plus = matches!(plus, PlusHandling::Space);
    if !(input.contains('%') || (replace_plus && input.contains('+'))) {
        return None;
    }
    let bytes = input.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0_usize;
    while let Some(&byte) = bytes.get(index) {
        if replace_plus && byte == b'+' {
            decoded.push(b' ');
            index = index.saturating_add(1);
            continue;
        }
        if byte == b'%'
            && let Some(&high) = bytes.get(index.saturating_add(1))
            && let Some(&low) = bytes.get(index.saturating_add(2))
            && let (Some(hi), Some(lo)) = (hex_value(high), hex_value(low))
        {
            decoded.push((hi << 4) | lo);
            index = index.saturating_add(3);
            continue;
        }
        decoded.push(byte);
        index = index.saturating_add(1);
    }
    if let Ok(text) = String::from_utf8(decoded)
        && text != input
    {
        return Some(text);
    }
    None
}

fn base64_char(index: u8) -> char {
    BASE64_STANDARD
        .get(usize::from(index & 0x3f))
        .copied()
        .map_or('A', char::from)
}

fn hex_char(nibble: u8, table: &[u8; 16]) -> char {
    table
        .get(usize::from(nibble & 0x0f))
        .copied()
        .map_or('0', char::from)
}

const fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte.saturating_sub(b'0')),
        b'a'..=b'f' => Some(byte.saturating_sub(b'a').saturating_add(10)),
        b'A'..=b'F' => Some(byte.saturating_sub(b'A').saturating_add(10)),
        _ => None,
    }
}
