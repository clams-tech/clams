#![doc = "BIP-329 JSON Lines parser and single-line transaction label formatter."]

use std::collections::BTreeMap;

use clams_storage_sqlite::api::event_metadata::{EventAnnotationTextError, EventNote};
use serde::Serialize;
use serde_json::{Map, Value};
use thiserror::Error;

use super::origin_descriptor::{OriginParseMode, normalize_bip329_origin};

#[doc = "Failure to parse one line of a BIP-329 JSON Lines document."]
#[non_exhaustive]
#[derive(Debug, Error)]
pub enum Bip329ParseError {
    #[doc = "The line is not valid JSON."]
    #[error("line {line}: invalid JSON: {source}")]
    InvalidJson {
        #[doc = "1-based line number in the input."]
        line: usize,
        #[doc = "Underlying JSON parser error."]
        #[source]
        source: serde_json::Error,
    },
    #[doc = "The parsed JSON value is not an object."]
    #[error("line {line}: BIP-329 record must be a JSON object")]
    NotAnObject {
        #[doc = "1-based line number in the input."]
        line: usize,
    },
    #[doc = "A standard BIP-329 field is absent or has the wrong JSON type."]
    #[error("line {line}: field `{field}` must be {expected}")]
    MissingOrInvalidField {
        #[doc = "1-based line number in the input."]
        line: usize,
        #[doc = "Name of the invalid or missing field."]
        field: &'static str,
        #[doc = "Expected JSON type description."]
        expected: &'static str,
    },
    #[doc = "A `type: \"tx\"` record carries a `ref` that is not a 64-character hexadecimal txid."]
    #[error("line {line}: field `ref` must be a 64-character hexadecimal txid")]
    InvalidTxid {
        #[doc = "1-based line number in the input."]
        line: usize,
    },
    #[doc = "A `type: \"tx\"` record carries an `origin` that is not a valid BIP-329 abbreviated descriptor."]
    #[error(
        "line {line}: field `origin` must be an abbreviated BIP-380 descriptor without keys, child paths or checksum"
    )]
    InvalidOrigin {
        #[doc = "1-based line number in the input."]
        line: usize,
    },
    #[doc = "A `type: \"tx\"` label fails event-note validation."]
    #[error("line {line}: invalid label: {source}")]
    InvalidLabel {
        #[doc = "1-based line number in the input."]
        line: usize,
        #[doc = "Underlying event-note validation failure."]
        #[source]
        source: EventAnnotationTextError,
    },
}

#[doc = "Failure to format a BIP-329 transaction label record."]
#[non_exhaustive]
#[derive(Debug, Error)]
pub enum Bip329FormatError {
    #[doc = "The transaction reference is not a 64-character hexadecimal txid."]
    #[error("BIP-329 tx reference must be a 64-character hexadecimal txid")]
    InvalidTxid,
    #[doc = "The supplied origin is not a valid BIP-329 abbreviated descriptor."]
    #[error(
        "BIP-329 origin must be an abbreviated BIP-380 descriptor without keys, child paths or checksum"
    )]
    InvalidOrigin,
    #[doc = "JSON serialization failed."]
    #[error("failed to serialize BIP-329 record: {0}")]
    Json(#[from] serde_json::Error),
}

#[doc = "Validated transaction labels and line counts parsed from a BIP-329 JSONL document."]
#[non_exhaustive]
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ParsedBip329Labels {
    #[doc = "Total non-blank JSONL lines parsed."]
    pub total_lines: u64,
    #[doc = "Number of `type == \"tx\"` lines parsed."]
    pub tx_records: u64,
    #[doc = "Per-txid validated notes partitioned by optional canonical BIP-329 abbreviated `origin`."]
    pub tx_origin_labels: BTreeMap<String, BTreeMap<Option<String>, EventNote>>,
    #[doc = "Number of `type == \"tx\"` lines that replaced an earlier label for the same txid and origin."]
    pub duplicate_tx_lines: u64,
    #[doc = "Number of `type == \"tx\"` lines skipped because `label` was absent, null or whitespace-only."]
    pub skipped_empty_label: u64,
    #[doc = "Number of valid BIP-329 lines skipped because `type` was not `tx`."]
    pub skipped_unsupported_type: u64,
}

#[derive(Serialize)]
struct Bip329TxLine<'a> {
    #[serde(rename = "type")]
    record_type: &'static str,
    #[serde(rename = "ref")]
    reference: &'a str,
    label: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    origin: Option<&'a str>,
}

#[doc = "Parses a BIP-329 JSON Lines document into validated transaction labels and summary counts."]
#[doc = ""]
#[doc = "Strips an optional leading UTF-8 BOM, skips blank lines, ignores non-`tx` record types and"]
#[doc = "optional additional fields, counts omitted or empty `tx` labels without error, and preserves"]
#[doc = "per-`origin` labels with last-wins semantics within each `(txid, origin)` pair."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Fails fast with a 1-based line number on malformed JSON, non-object records, invalid required"]
#[doc = "fields, invalid `tx` references, invalid abbreviated `origin` descriptors, multiline labels or"]
#[doc = "invalid note text."]
pub fn parse_bip329_jsonl(input: &str) -> Result<ParsedBip329Labels, Bip329ParseError> {
    let input = input.strip_prefix('\u{feff}').unwrap_or(input);
    let mut parsed = ParsedBip329Labels::default();
    for (index, raw_line) in input.lines().enumerate() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let line = index.saturating_add(1);
        parsed.total_lines = parsed.total_lines.saturating_add(1);
        parse_line(line, trimmed, &mut parsed)?;
    }
    Ok(parsed)
}

#[doc = "Formats one transaction note as a single compact BIP-329 JSONL record without a trailing newline."]
#[doc = ""]
#[doc = "Normalizes `txid` to lowercase hexadecimal and canonicalizes any supplied BIP-329 abbreviated `origin`."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Returns [`Bip329FormatError::InvalidTxid`] for malformed txids, [`Bip329FormatError::InvalidOrigin`]"]
#[doc = "for malformed abbreviated descriptor origins, or [`Bip329FormatError::Json`] if serialization fails."]
pub fn format_bip329_tx_line(
    txid: &str,
    note: &EventNote,
    origin: Option<&str>,
) -> Result<String, Bip329FormatError> {
    let normalized_txid = normalize_txid(txid).ok_or(Bip329FormatError::InvalidTxid)?;
    let normalized_origin = origin
        .map(|raw| {
            normalize_bip329_origin(raw, OriginParseMode::Export)
                .ok_or(Bip329FormatError::InvalidOrigin)
        })
        .transpose()?;
    Ok(serde_json::to_string(&Bip329TxLine {
        record_type: "tx",
        reference: &normalized_txid,
        label: note.as_str(),
        origin: normalized_origin.as_deref(),
    })?)
}

fn parse_line(
    line: usize,
    trimmed: &str,
    parsed: &mut ParsedBip329Labels,
) -> Result<(), Bip329ParseError> {
    let value: Value = serde_json::from_str(trimmed)
        .map_err(|source| Bip329ParseError::InvalidJson { line, source })?;
    let Some(object) = value.as_object() else {
        return Err(Bip329ParseError::NotAnObject { line });
    };
    let record_type = required_non_empty_string(object, line, "type")?;
    let reference = required_non_empty_string(object, line, "ref")?;
    if record_type != "tx" {
        parsed.skipped_unsupported_type = parsed.skipped_unsupported_type.saturating_add(1);
        return Ok(());
    }
    parse_tx_record(object, line, reference, parsed)
}

fn parse_tx_record(
    object: &Map<String, Value>,
    line: usize,
    reference: &str,
    parsed: &mut ParsedBip329Labels,
) -> Result<(), Bip329ParseError> {
    parsed.tx_records = parsed.tx_records.saturating_add(1);
    let Some(txid) = normalize_txid(reference) else {
        return Err(Bip329ParseError::InvalidTxid { line });
    };
    let label = optional_string(object, line, "label")?;
    let Some(raw_label) = label else {
        parsed.skipped_empty_label = parsed.skipped_empty_label.saturating_add(1);
        return Ok(());
    };
    if raw_label.chars().any(char::is_control) {
        return Err(Bip329ParseError::InvalidLabel {
            line,
            source: EventAnnotationTextError::ControlCharacter { kind: "note" },
        });
    }
    if raw_label.trim().is_empty() {
        parsed.skipped_empty_label = parsed.skipped_empty_label.saturating_add(1);
        return Ok(());
    }
    let origin = parse_optional_origin(object, line)?;
    let note = EventNote::parse(raw_label)
        .map_err(|source| Bip329ParseError::InvalidLabel { line, source })?;
    let replaced = parsed
        .tx_origin_labels
        .entry(txid)
        .or_default()
        .insert(origin, note)
        .is_some();
    if replaced {
        parsed.duplicate_tx_lines = parsed.duplicate_tx_lines.saturating_add(1);
    }
    Ok(())
}

fn required_non_empty_string<'a>(
    object: &'a Map<String, Value>,
    line: usize,
    field: &'static str,
) -> Result<&'a str, Bip329ParseError> {
    object
        .get(field)
        .and_then(Value::as_str)
        .filter(|text| !text.trim().is_empty())
        .ok_or(Bip329ParseError::MissingOrInvalidField {
            line,
            field,
            expected: "a non-empty string",
        })
}

fn optional_string<'a>(
    object: &'a Map<String, Value>,
    line: usize,
    field: &'static str,
) -> Result<Option<&'a str>, Bip329ParseError> {
    match object.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.as_str())),
        Some(_) => Err(Bip329ParseError::MissingOrInvalidField {
            line,
            field,
            expected: "a string or null",
        }),
    }
}

fn parse_optional_origin(
    object: &Map<String, Value>,
    line: usize,
) -> Result<Option<String>, Bip329ParseError> {
    let Some(raw) = optional_string(object, line, "origin")? else {
        return Ok(None);
    };
    if raw.chars().any(char::is_control) {
        return Err(Bip329ParseError::InvalidOrigin { line });
    }
    if raw.trim().is_empty() {
        return Ok(None);
    }
    normalize_bip329_origin(raw, OriginParseMode::Import)
        .map(Some)
        .ok_or(Bip329ParseError::InvalidOrigin { line })
}

fn normalize_txid(raw: &str) -> Option<String> {
    if raw.len() == 64 && raw.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Some(raw.to_ascii_lowercase())
    } else {
        None
    }
}
