#![doc = r" Secret scrubbing and sensitive HTTP header and URL extraction for transport errors."]

use std::cmp::Reverse;
use std::collections::BTreeSet;

use reqwest::Url;
use reqwest::header::{HeaderMap, HeaderName};

mod encode;

#[doc = r" Replacement text substituted for every matched secret."]
const REDACTED: &str = "<redacted>";

#[doc = r" Minimum trimmed byte length required before a heuristic cookie or query value is extracted as a secret."]
const MIN_HEURISTIC_SECRET_BYTES: usize = 6;

#[doc = r" Lowercase delimited HTTP header name segments that always carry credential material."]
const SENSITIVE_HEADER_SEGMENTS: &[&str] = &[
    "authorization",
    "auth",
    "token",
    "secret",
    "apikey",
    "passphrase",
    "password",
    "passwd",
    "signature",
    "sign",
    "credential",
    "cookie",
    "macaroon",
    "rune",
];

#[doc = r" Lowercase HTTP header name segments that qualify a `key` segment as a credential header."]
const KEY_HEADER_QUALIFIERS: &[&str] = &["api", "access", "auth", "secret", "private", "client"];

#[doc = r" Lowercase delimited query parameter key segments that indicate credential or token values."]
const SENSITIVE_QUERY_SEGMENTS: &[&str] = &[
    "token",
    "secret",
    "key",
    "apikey",
    "password",
    "passwd",
    "passphrase",
    "auth",
    "sig",
    "signature",
    "macaroon",
    "rune",
    "credential",
    "cookie",
];

#[derive(Clone, Copy)]
enum AuthScheme {
    Basic,
    Other,
}

#[doc = r" Replaces every occurrence of each non-empty UTF-8 secret in `text` with `<redacted>`."]
#[doc = r""]
#[doc = r" Matches raw secrets as well as percent-encoded (uppercase, lowercase, and `+`-space)"]
#[doc = r#" and JSON-escaped (`\/`, `\"`, `\\`) forms, merging overlapping matches so a shorter"#]
#[doc = r" secret never splits or leaves a fragment of a longer one."]
#[must_use]
pub fn scrub_secrets(text: &str, secrets: &[&[u8]]) -> String {
    if text.is_empty() || secrets.is_empty() {
        return text.to_owned();
    }
    let candidates = collect_candidates(secrets);
    if candidates.is_empty() {
        return text.to_owned();
    }
    let mut spans = collect_match_spans(text, &candidates);
    if spans.is_empty() {
        return text.to_owned();
    }
    apply_redaction_spans(text, &mut spans)
}

#[doc = r" Reports whether `name` is an HTTP header that typically carries credentials or auth tokens."]
#[must_use]
pub fn is_sensitive_header_name(name: &HeaderName) -> bool {
    let mut has_key = false;
    let mut has_key_qualifier = false;
    for segment in name.as_str().split(['-', '_']) {
        if SENSITIVE_HEADER_SEGMENTS.contains(&segment) {
            return true;
        }
        if segment == "key" {
            has_key = true;
        } else if KEY_HEADER_QUALIFIERS.contains(&segment) {
            has_key_qualifier = true;
        }
    }
    has_key && has_key_qualifier
}

#[doc = r" Extracts deduplicated secret byte slices from sensitive or auth-bearing HTTP headers."]
#[doc = r""]
#[doc = r" Inspects every header marked sensitive via `HeaderValue::is_sensitive` or matching"]
#[doc = r" [`is_sensitive_header_name`], capturing the trimmed full value, the token following a"]
#[doc = r" case-insensitive `Bearer`, `Basic`, or `Token` scheme prefix (plus base64-decoded"]
#[doc = r" credentials for `Basic`), and non-trivial individual cookie values from `Cookie` and"]
#[doc = r" `Set-Cookie` headers."]
#[must_use]
pub fn extract_header_secrets(headers: &HeaderMap) -> Vec<Vec<u8>> {
    let mut secrets = Vec::new();
    for (name, value) in headers {
        if !value.is_sensitive() && !is_sensitive_header_name(name) {
            continue;
        }
        let trimmed = value.as_bytes().trim_ascii();
        if trimmed.is_empty() {
            continue;
        }
        push_unique(&mut secrets, trimmed);
        if let Ok(text) = std::str::from_utf8(trimmed) {
            if let Some((scheme, token)) = parse_auth_scheme(text) {
                push_unique(&mut secrets, token.as_bytes());
                if matches!(scheme, AuthScheme::Basic) {
                    collect_basic_auth_secrets(token, &mut secrets);
                }
            }
            collect_cookie_secrets(name, text, &mut secrets);
        }
    }
    secrets
}

#[doc = r" Extracts deduplicated secret byte slices from URL userinfo and sensitive query parameters."]
#[must_use]
pub fn extract_url_secrets(url: &Url) -> Vec<Vec<u8>> {
    let mut secrets = Vec::new();
    collect_url_userinfo(url, &mut secrets);
    for (key, value) in url.query_pairs() {
        if !is_sensitive_query_key(&key) || !is_heuristic_secret_value(&value) {
            continue;
        }
        push_trimmed_value(&mut secrets, &value);
    }
    if let Some(query) = url.query() {
        collect_raw_query_secrets(query, &mut secrets);
    }
    secrets
}

fn collect_url_userinfo(url: &Url, secrets: &mut Vec<Vec<u8>>) {
    let username = url.username();
    let password = url.password();
    let has_password = password.is_some_and(|value| !value.is_empty());
    if let Some(pass) = password
        && !pass.is_empty()
    {
        push_unique_with_percent_decoded(secrets, pass);
        if !username.is_empty() {
            let userinfo = format!("{username}:{pass}");
            push_unique_with_percent_decoded(secrets, &userinfo);
        }
    } else if !username.is_empty() {
        push_unique_with_percent_decoded(secrets, username);
    }
    if !username.is_empty() || has_password {
        let decoded_user = encode::percent_decode(username);
        let user = decoded_user.as_deref().unwrap_or(username);
        let decoded_pass = password.and_then(encode::percent_decode);
        let pass = decoded_pass.as_deref().or(password).unwrap_or_default();
        let credentials = format!("{user}:{pass}");
        let basic_token = encode::base64_encode(credentials.as_bytes());
        push_unique(secrets, basic_token.as_bytes());
    }
}

fn collect_raw_query_secrets(query: &str, secrets: &mut Vec<Vec<u8>>) {
    for pair in query.split('&') {
        let Some((raw_key, raw_value)) = pair.split_once('=') else {
            continue;
        };
        let sensitive = is_sensitive_query_key(raw_key)
            || encode::form_decode(raw_key).is_some_and(|decoded| is_sensitive_query_key(&decoded));
        if !sensitive {
            continue;
        }
        let decoded = encode::form_decode(raw_value);
        let decoded_value = decoded.as_deref().unwrap_or(raw_value);
        if !is_heuristic_secret_value(decoded_value) {
            continue;
        }
        push_trimmed_value(secrets, raw_value);
    }
}

fn collect_cookie_secrets(name: &HeaderName, text: &str, secrets: &mut Vec<Vec<u8>>) {
    match name.as_str() {
        "cookie" => {
            for item in text.split(';') {
                push_cookie_value(item, secrets);
            }
        }
        "set-cookie" => {
            if let Some(first) = text.split(';').next() {
                push_cookie_value(first, secrets);
            }
        }
        _ => {}
    }
}

fn push_cookie_value(item: &str, secrets: &mut Vec<Vec<u8>>) {
    if let Some((_, raw_value)) = item.split_once('=') {
        let value = raw_value.trim();
        if is_heuristic_secret_value(value) {
            push_unique(secrets, value.as_bytes());
        }
    }
}

fn is_heuristic_secret_value(value: &str) -> bool {
    let trimmed = value.trim();
    trimmed.len() >= MIN_HEURISTIC_SECRET_BYTES
        && !trimmed.eq_ignore_ascii_case("true")
        && !trimmed.eq_ignore_ascii_case("false")
}

fn is_sensitive_query_key(key: &str) -> bool {
    key.split(['_', '-', '.']).any(|segment| {
        SENSITIVE_QUERY_SEGMENTS
            .iter()
            .any(|sensitive| segment.eq_ignore_ascii_case(sensitive))
    })
}

fn push_trimmed_value(secrets: &mut Vec<Vec<u8>>, value: &str) {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return;
    }
    push_unique(secrets, value.as_bytes());
    if trimmed != value {
        push_unique(secrets, trimmed.as_bytes());
    }
}

fn push_unique_with_percent_decoded(secrets: &mut Vec<Vec<u8>>, raw: &str) {
    push_unique(secrets, raw.as_bytes());
    if let Some(decoded) = encode::percent_decode(raw) {
        push_unique(secrets, decoded.as_bytes());
    }
}

fn push_unique(secrets: &mut Vec<Vec<u8>>, candidate: &[u8]) {
    if candidate.is_empty()
        || secrets
            .iter()
            .any(|existing| existing.as_slice() == candidate)
    {
        return;
    }
    secrets.push(candidate.to_vec());
}

fn parse_auth_scheme(value: &str) -> Option<(AuthScheme, &str)> {
    let (scheme, rest) = value.split_once(char::is_whitespace)?;
    let kind = if scheme.eq_ignore_ascii_case("basic") {
        AuthScheme::Basic
    } else if scheme.eq_ignore_ascii_case("bearer") || scheme.eq_ignore_ascii_case("token") {
        AuthScheme::Other
    } else {
        return None;
    };
    let token = rest.trim();
    if token.is_empty() {
        return None;
    }
    Some((kind, token))
}

fn collect_basic_auth_secrets(token: &str, secrets: &mut Vec<Vec<u8>>) {
    let Some(decoded_bytes) = encode::base64_decode(token) else {
        return;
    };
    let Ok(decoded) = std::str::from_utf8(&decoded_bytes) else {
        return;
    };
    match decoded.split_once(':') {
        Some((_, pass)) if !pass.is_empty() => {
            push_unique(secrets, pass.as_bytes());
            push_unique(secrets, decoded.as_bytes());
        }
        Some((user, _)) if !user.is_empty() => {
            push_unique(secrets, user.as_bytes());
        }
        None if !decoded.is_empty() => {
            push_unique(secrets, decoded.as_bytes());
        }
        Some(_) | None => {}
    }
}

fn collect_candidates(secrets: &[&[u8]]) -> Vec<String> {
    let mut unique = BTreeSet::new();
    for &secret in secrets {
        let Ok(raw) = std::str::from_utf8(secret) else {
            continue;
        };
        if raw.is_empty() {
            continue;
        }
        unique.insert(raw.to_owned());
        encode::insert_encoded_variants(raw, &mut unique);
    }
    let mut ordered: Vec<String> = unique.into_iter().collect();
    ordered.sort_by_key(|candidate| Reverse(candidate.len()));
    ordered
}

fn collect_match_spans(text: &str, candidates: &[String]) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    for candidate in candidates {
        for (start, matched) in text.match_indices(candidate.as_str()) {
            if let Some(end) = start.checked_add(matched.len()) {
                spans.push((start, end));
            }
        }
    }
    spans
}

fn apply_redaction_spans(text: &str, spans: &mut [(usize, usize)]) -> String {
    spans.sort_unstable_by_key(|&(start, end)| (start, Reverse(end)));
    let Some(&(mut merged_start, mut merged_end)) = spans.first() else {
        return text.to_owned();
    };
    let mut out = String::with_capacity(text.len());
    let mut cursor = 0_usize;
    for &(start, end) in spans.get(1..).unwrap_or_default() {
        if start < merged_end {
            merged_end = merged_end.max(end);
        } else {
            push_slice(&mut out, text, cursor, merged_start);
            out.push_str(REDACTED);
            cursor = merged_end;
            merged_start = start;
            merged_end = end;
        }
    }
    push_slice(&mut out, text, cursor, merged_start);
    out.push_str(REDACTED);
    if let Some(suffix) = text.get(merged_end..) {
        out.push_str(suffix);
    }
    out
}

fn push_slice(out: &mut String, text: &str, start: usize, end: usize) {
    if let Some(segment) = text.get(start..end) {
        out.push_str(segment);
    }
}

