#![doc = r" Pattern scrubbing of free text, such as provider error messages, before it reaches a log."]
#![doc = r""]
#![doc = r" Text is split into tokens at whitespace, brackets and delimiters. Each token that looks"]
#![doc = r" like a URL, path, host, long hex value, long encoded identifier or amount is replaced by its"]
#![doc = r" keyed-hash mask. A double-quoted value, which in Clams and provider messages is a label,"]
#![doc = r" selector or payload, is masked whole; a quoted JSON key stays readable. Clams UUIDs, words"]
#![doc = r" and small numbers stay readable. Values typed on the command line are masked first, wherever"]
#![doc = r" they occur, because a label echoed without quotes has no shape to recognise."]

use super::mask::{Kind, Masker};

#[doc = r" Characters that end a token and are copied through unchanged."]
const SEPARATORS: &[char] = &[
    '\'', '`', '(', ')', '[', ']', '{', '}', ',', ';', '<', '>', '|', '=',
];

#[doc = r" Shortest run of encoded characters treated as an address, key, invoice or credential."]
const MIN_ENCODED_LEN: usize = 20;

#[doc = r" Shortest all-hex token treated as a hash, txid or key."]
const MIN_HEX_LEN: usize = 32;

#[doc = r" Unit words that make the number before them an amount."]
const UNITS: &[&str] = &[
    "sat", "sats", "msat", "msats", "btc", "mbtc", "lbtc", "l-btc", "usd", "eur", "gbp", "cad",
    "aud", "chf", "jpy", "satoshi", "satoshis",
];

#[doc = r" Fragments of a preceding word that make the number after it an amount."]
const AMOUNT_WORDS: &[&str] = &["amount", "balance", "fee", "value", "total", "sat", "price"];

#[doc = r" Returns `text` with every private-looking token masked."]
pub(super) fn scrub(text: &str, masker: &Masker) -> String {
    let text = masker.mask_typed(text);
    let pieces = split(&text);
    let mut output = String::with_capacity(text.len());
    let mut previous_word = "";
    for (index, piece) in pieces.iter().enumerate() {
        match piece {
            Piece::Separator(separator) => output.push_str(separator),
            Piece::Quoted { content, key } => {
                if *key || content.is_empty() || is_mask(content) {
                    output.push_str(&scrub(content, masker));
                } else {
                    let kind = classify(content, "", "").unwrap_or(Kind::Label);
                    output.push_str(&masker.mask(kind, content));
                }
                previous_word = content;
            }
            Piece::Token(token) => {
                let (lead, core, trail) = trim(token);
                output.push_str(lead);
                let next_word = next_token(&pieces, index);
                match classify(core, previous_word, next_word) {
                    Some(kind) => output.push_str(&masker.mask(kind, core)),
                    None => output.push_str(core),
                }
                output.push_str(trail);
                if !core.is_empty() {
                    previous_word = core;
                }
            }
        }
    }
    output
}

enum Piece<'text> {
    Token(&'text str),
    Separator(&'text str),
    Quoted { content: &'text str, key: bool },
}

fn split(text: &str) -> Vec<Piece<'_>> {
    let mut pieces = Vec::new();
    let mut rest = text;
    while let Some(open) = rest.find('"') {
        let (before, quoted) = rest.split_at(open);
        split_plain(before, &mut pieces);
        pieces.push(Piece::Separator("\""));
        let inner = quoted.strip_prefix('"').unwrap_or(quoted);
        rest = inner;
        if let Some(close) = closing_quote(inner) {
            let (content, after) = inner.split_at(close);
            let after = after.strip_prefix('"').unwrap_or(after);
            pieces.push(Piece::Quoted {
                content,
                key: after.starts_with(':'),
            });
            pieces.push(Piece::Separator("\""));
            rest = after;
        }
    }
    split_plain(rest, &mut pieces);
    pieces
}

#[doc = r" The offset of the first double quote not escaped by a backslash."]
fn closing_quote(text: &str) -> Option<usize> {
    let mut escaped = false;
    for (offset, character) in text.char_indices() {
        if escaped {
            escaped = false;
        } else if character == '\\' {
            escaped = true;
        } else if character == '"' {
            return Some(offset);
        }
    }
    None
}

fn split_plain<'text>(text: &'text str, pieces: &mut Vec<Piece<'text>>) {
    for chunk in text.split_inclusive(is_separator) {
        let mut characters = chunk.chars();
        match characters.next_back() {
            Some(last) if is_separator(last) => {
                let (token, separator) = chunk.split_at(characters.as_str().len());
                if !token.is_empty() {
                    pieces.push(Piece::Token(token));
                }
                pieces.push(Piece::Separator(separator));
            }
            Some(_) | None => pieces.push(Piece::Token(chunk)),
        }
    }
}

fn is_separator(character: char) -> bool {
    character.is_whitespace() || SEPARATORS.contains(&character)
}

fn next_token<'text>(pieces: &[Piece<'text>], index: usize) -> &'text str {
    pieces
        .iter()
        .skip(index.saturating_add(1))
        .find_map(|piece| match piece {
            Piece::Token(token) => Some(trim(token).1),
            Piece::Quoted { content, .. } => Some(*content),
            Piece::Separator(_) => None,
        })
        .unwrap_or("")
}

#[doc = r" Splits leading `:` and trailing sentence punctuation from a token."]
fn trim(token: &str) -> (&str, &str, &str) {
    let rest = token.trim_start_matches(':');
    let lead = token.strip_suffix(rest).unwrap_or("");
    let core = rest.trim_end_matches(['.', ':', '!', '?']);
    (lead, core, rest.strip_prefix(core).unwrap_or(""))
}

#[doc = r" A `kind:tag` mask already in the text, such as a typed value masked before scrubbing."]
fn is_mask(token: &str) -> bool {
    token.split_once(':').is_some_and(|(kind, tag)| {
        !kind.is_empty()
            && kind.bytes().all(|byte| byte.is_ascii_lowercase())
            && tag.len() == 8
            && tag
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    })
}

fn classify(token: &str, previous: &str, next: &str) -> Option<Kind> {
    if token.is_empty() || is_uuid(token) || is_mask(token) {
        return None;
    }
    if token.contains("://") {
        return Some(Kind::Host);
    }
    if is_path(token) {
        return Some(Kind::Path);
    }
    let base = strip_port(token);
    if is_hex(base) && base.len() >= MIN_HEX_LEN {
        return Some(Kind::Hex);
    }
    if is_host(base) {
        return Some(Kind::Host);
    }
    if is_encoded(token) {
        return Some(Kind::Identifier);
    }
    is_amount(token, previous, next).then_some(Kind::Amount)
}

fn is_path(token: &str) -> bool {
    if token.len() <= 1 {
        return false;
    }
    if token.contains('/') || token.starts_with(r"\\") {
        return true;
    }
    let bytes = token.as_bytes();
    if let [drive, b':', b'\\', ..] = bytes
        && drive.is_ascii_alphabetic()
    {
        return true;
    }
    !token.contains(' ')
        && bytes.windows(2).any(|pair| {
            matches!(
                pair,
                [b'\\', next]
                    if next.is_ascii_alphanumeric()
                        || matches!(next, b'\\' | b'.' | b'_' | b'-' | b'?')
            )
        })
}

fn is_uuid(token: &str) -> bool {
    let groups: Vec<&str> = token.split('-').collect();
    groups.len() == 5
        && groups
            .iter()
            .zip([8, 4, 4, 4, 12])
            .all(|(group, length)| group.len() == length && is_hex(group))
}

fn is_hex(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

#[doc = r" Drops a trailing `:digits` port or output index."]
fn strip_port(token: &str) -> &str {
    match token.rsplit_once(':') {
        Some((head, tail)) if !tail.is_empty() && tail.bytes().all(|b| b.is_ascii_digit()) => head,
        _ => token,
    }
}

#[doc = r" A dotted IPv4 address or a domain name whose last label is alphabetic."]
fn is_host(text: &str) -> bool {
    let labels: Vec<&str> = text.split('.').collect();
    if labels.len() < 2
        || labels
            .iter()
            .any(|label| label.is_empty() || !label.bytes().all(is_host_byte))
    {
        return false;
    }
    let numeric = labels
        .iter()
        .all(|label| label.bytes().all(|b| b.is_ascii_digit()));
    if numeric {
        return labels.len() == 4;
    }
    labels
        .last()
        .is_some_and(|last| last.len() >= 2 && last.bytes().all(|byte| byte.is_ascii_alphabetic()))
}

const fn is_host_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'-'
}

#[doc = r" A long run of base58, bech32 or base64 characters mixing letters and digits."]
fn is_encoded(token: &str) -> bool {
    token.len() >= MIN_ENCODED_LEN
        && token
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"+/=_-".contains(&byte))
        && token.bytes().any(|byte| byte.is_ascii_digit())
        && token.bytes().any(|byte| byte.is_ascii_alphabetic())
}

fn is_amount(token: &str, previous: &str, next: &str) -> bool {
    let symbol_stripped = token.trim_start_matches(['$', '€', '£', '-', '+']);
    let digits_end = symbol_stripped
        .find(|character: char| !(character.is_ascii_digit() || character == '.'))
        .unwrap_or(symbol_stripped.len());
    let (number, unit) = symbol_stripped.split_at(digits_end);
    if !number.bytes().any(|byte| byte.is_ascii_digit()) {
        return false;
    }
    if symbol_stripped.len() != token.len() && !token.starts_with(['-', '+']) {
        return true;
    }
    if !unit.is_empty() {
        return is_unit(unit);
    }
    let previous = previous.to_ascii_lowercase();
    is_unit(next) || AMOUNT_WORDS.iter().any(|word| previous.contains(word))
}

fn is_unit(word: &str) -> bool {
    let lower = word.to_ascii_lowercase();
    UNITS.contains(&lower.as_str())
}
