#![doc = "Validation, canonicalization and comparison of BIP-329 abbreviated BIP-380 key-origin descriptors."]

const HARDENED_BOUNDARY: u32 = 1 << 31;

const PLACEHOLDER_FINGERPRINT: &str = "00000000";

const FORBIDDEN_ORIGIN_KEY_PREFIXES: [&str; 8] = [
    "xpub", "tpub", "xprv", "tprv", "ypub", "zpub", "upub", "vpub",
];

const HASH_FUNCTIONS: [&str; 4] = ["sha256", "hash256", "ripemd160", "hash160"];

const MIN_RAW_KEY_TOKEN_LEN: usize = 32;

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum OriginParseMode {
    Import,
    Export,
}

struct OriginWalker {
    output: String,
    paren_depth: usize,
    brace_depth: usize,
    origin_count: usize,
}

impl OriginWalker {
    fn new(capacity: usize) -> Self {
        Self {
            output: String::with_capacity(capacity),
            paren_depth: 0,
            brace_depth: 0,
            origin_count: 0,
        }
    }

    fn step_open_paren(&mut self, index: usize) -> Option<usize> {
        let valid_prefix = matches!(
            self.output.as_bytes().last(),
            Some(b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'_' | b':')
        );
        if !valid_prefix {
            return None;
        }
        self.paren_depth = self.paren_depth.checked_add(1)?;
        self.output.push('(');
        index.checked_add(1)
    }

    fn step_close_paren(&mut self, index: usize, total_len: usize) -> Option<usize> {
        self.paren_depth = self.paren_depth.checked_sub(1)?;
        self.output.push(')');
        let next = index.checked_add(1)?;
        if self.paren_depth == 0 && next != total_len {
            return None;
        }
        Some(next)
    }

    fn step_open_brace(&mut self, index: usize) -> Option<usize> {
        if self.paren_depth == 0 {
            return None;
        }
        self.brace_depth = self.brace_depth.checked_add(1)?;
        self.output.push('{');
        index.checked_add(1)
    }

    fn step_close_brace(&mut self, index: usize) -> Option<usize> {
        self.brace_depth = self.brace_depth.checked_sub(1)?;
        self.output.push('}');
        index.checked_add(1)
    }

    fn step_key_origin(&mut self, raw: &str, index: usize) -> Option<usize> {
        if self.paren_depth == 0 {
            return None;
        }
        let next = append_canonical_key_origin(raw, index, &mut self.output)?;
        self.origin_count = self.origin_count.checked_add(1)?;
        Some(next)
    }
}

pub(super) fn normalize_bip329_origin(raw: &str, mode: OriginParseMode) -> Option<String> {
    let body = strip_allowed_query_annotation(raw, mode)?;
    if !has_valid_origin_envelope(body) {
        return None;
    }
    let bytes = body.as_bytes();
    let mut walker = OriginWalker::new(body.len());
    let mut index = 0;

    while let Some(&byte) = bytes.get(index) {
        index = match byte {
            b'(' => walker.step_open_paren(index)?,
            b')' => walker.step_close_paren(index, bytes.len())?,
            b'{' => walker.step_open_brace(index)?,
            b'}' => walker.step_close_brace(index)?,
            b'[' => walker.step_key_origin(body, index)?,
            b']' => return None,
            _ => {
                walker.output.push(char::from(byte));
                index.checked_add(1)?
            }
        };
    }

    if walker.paren_depth != 0 || walker.brace_depth != 0 || walker.origin_count == 0 {
        return None;
    }
    if contains_embedded_key_outside_origins(&walker.output) {
        return None;
    }
    Some(canonicalize_sortedmulti_signers(&walker.output))
}

pub(super) fn origins_match_with_placeholder(left: &str, right: &str) -> bool {
    let mut left_parts = split_origin_segments(left);
    let mut right_parts = split_origin_segments(right);
    if left_parts.len() != right_parts.len() {
        return false;
    }
    let mut used_placeholder = false;
    for (left_part, right_part) in left_parts.drain(..).zip(right_parts.drain(..)) {
        match (left_part, right_part) {
            (Segment::Text(a), Segment::Text(b)) if a == b => {}
            (Segment::KeyOrigin(fp_a, path_a), Segment::KeyOrigin(fp_b, path_b))
                if path_a == path_b =>
            {
                if fp_a != fp_b {
                    if fp_a == PLACEHOLDER_FINGERPRINT || fp_b == PLACEHOLDER_FINGERPRINT {
                        used_placeholder = true;
                    } else {
                        return false;
                    }
                }
            }
            _ => return false,
        }
    }
    used_placeholder
}

fn strip_allowed_query_annotation(raw: &str, mode: OriginParseMode) -> Option<&str> {
    let Some((prefix, query)) = raw.split_once('?') else {
        return Some(raw);
    };
    if mode == OriginParseMode::Export {
        return None;
    }
    let height = query.strip_prefix("bh=")?;
    if height.is_empty() || !height.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Some(prefix)
}

fn has_valid_origin_envelope(raw: &str) -> bool {
    if raw.is_empty()
        || !raw.is_ascii()
        || raw
            .bytes()
            .any(|byte| byte.is_ascii_control() || byte.is_ascii_whitespace())
        || raw.contains('#')
        || raw.contains('*')
        || raw.contains('?')
    {
        return false;
    }
    if !matches!(raw.as_bytes().first(), Some(b'a'..=b'z')) || !raw.ends_with(')') {
        return false;
    }
    let lowered = raw.to_ascii_lowercase();
    !FORBIDDEN_ORIGIN_KEY_PREFIXES
        .iter()
        .any(|prefix| lowered.contains(prefix))
}

fn contains_embedded_key_outside_origins(canonical: &str) -> bool {
    let mut in_brackets = false;
    let mut token_start: Option<usize> = None;
    let bytes = canonical.as_bytes();
    for (index, &byte) in bytes.iter().enumerate() {
        if byte == b'[' {
            if token_is_embedded_key(canonical, token_start.take(), index) {
                return true;
            }
            in_brackets = true;
            continue;
        }
        if byte == b']' {
            in_brackets = false;
            continue;
        }
        if in_brackets {
            continue;
        }
        if byte.is_ascii_alphanumeric() {
            token_start.get_or_insert(index);
        } else if token_is_embedded_key(canonical, token_start.take(), index) {
            return true;
        }
    }
    token_is_embedded_key(canonical, token_start, bytes.len())
}

fn token_is_embedded_key(canonical: &str, start: Option<usize>, end: usize) -> bool {
    let Some(start) = start else {
        return false;
    };
    if end.saturating_sub(start) < MIN_RAW_KEY_TOKEN_LEN {
        return false;
    }
    let prefix = canonical.get(..start).unwrap_or("");
    let inside_hash_fn = HASH_FUNCTIONS.iter().any(|name| {
        prefix
            .strip_suffix('(')
            .and_then(|before_paren| before_paren.strip_suffix(name))
            .is_some_and(|before_name| {
                !before_name
                    .as_bytes()
                    .last()
                    .is_some_and(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
            })
    });
    !inside_hash_fn
}

fn canonicalize_sortedmulti_signers(canonical: &str) -> String {
    let mut result = canonical.to_owned();
    for keyword in ["sortedmulti(", "sortedmulti_a("] {
        result = sort_calls_for_keyword(&result, keyword);
    }
    result
}

fn sort_calls_for_keyword(input: &str, keyword: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut cursor = 0;
    while let Some(rest) = input.get(cursor..) {
        let Some(offset) = rest.find(keyword) else {
            out.push_str(rest);
            break;
        };
        let call_start = cursor.saturating_add(offset);
        let args_start = call_start.saturating_add(keyword.len());
        let Some(args_rest) = input.get(args_start..) else {
            out.push_str(rest);
            break;
        };
        let Some(close_rel) = args_rest.find(')') else {
            out.push_str(rest);
            break;
        };
        let args = args_rest.get(..close_rel).unwrap_or("");
        if let Some(prefix) = input.get(cursor..args_start) {
            out.push_str(prefix);
        }
        out.push_str(&sort_threshold_origin_args(args));
        out.push(')');
        cursor = args_start.saturating_add(close_rel).saturating_add(1);
    }
    out
}

fn sort_threshold_origin_args(args: &str) -> String {
    let mut parts = args.split(',');
    let Some(threshold) = parts.next() else {
        return args.to_owned();
    };
    let mut signers: Vec<&str> = parts.collect();
    if signers.is_empty()
        || !signers
            .iter()
            .all(|part| part.starts_with('[') && part.ends_with(']'))
    {
        return args.to_owned();
    }
    signers.sort_unstable();
    let mut joined = String::with_capacity(args.len());
    joined.push_str(threshold);
    for signer in signers {
        joined.push(',');
        joined.push_str(signer);
    }
    joined
}

enum Segment<'a> {
    Text(&'a str),
    KeyOrigin(&'a str, &'a str),
}

fn split_origin_segments(canonical: &str) -> Vec<Segment<'_>> {
    let mut segments = Vec::new();
    let mut rest = canonical;
    while let Some((before, after_open)) = rest.split_once('[') {
        segments.push(Segment::Text(before));
        let Some((inside, after_close)) = after_open.split_once(']') else {
            segments.push(Segment::Text(after_open));
            return segments;
        };
        let (fingerprint, path) = inside.split_once('/').unwrap_or((inside, ""));
        segments.push(Segment::KeyOrigin(fingerprint, path));
        rest = after_close;
    }
    segments.push(Segment::Text(rest));
    segments
}

fn append_canonical_key_origin(raw: &str, open_index: usize, output: &mut String) -> Option<usize> {
    let rest = raw.get(open_index.checked_add(1)?..)?;
    let (inside, after) = rest.split_once(']')?;
    if !matches!(after.as_bytes().first(), Some(b')' | b',' | b'}')) {
        return None;
    }
    let canonical = canonicalize_key_origin(inside)?;
    output.push('[');
    output.push_str(&canonical);
    output.push(']');
    open_index
        .checked_add(1)?
        .checked_add(inside.len())?
        .checked_add(1)
}

fn canonicalize_key_origin(inside: &str) -> Option<String> {
    let mut parts = inside.split('/');
    let fingerprint = parts.next()?;
    if fingerprint.len() != 8 || !fingerprint.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let mut canonical = fingerprint.to_ascii_lowercase();
    for step in parts {
        let (digits, hardened) = match step.strip_suffix(['\'', 'h', 'H']) {
            Some(prefix) => (prefix, true),
            None => (step, false),
        };
        if digits.is_empty() {
            return None;
        }
        let value = parse_derivation_index(digits)?;
        canonical.push('/');
        canonical.push_str(&value.to_string());
        if hardened {
            canonical.push('\'');
        }
    }
    Some(canonical)
}

fn parse_derivation_index(digits: &str) -> Option<u32> {
    let mut value: u32 = 0;
    for byte in digits.bytes() {
        let digit = byte.checked_sub(b'0')?;
        if digit > 9 {
            return None;
        }
        value = value.checked_mul(10)?.checked_add(u32::from(digit))?;
    }
    (value < HARDENED_BOUNDARY).then_some(value)
}
