#![doc = "BIP-329 wallet transaction label parsing, formatting and batch annotation import."]

use std::collections::BTreeMap;

use clams_ledger::ConnectionId;
use clams_source::EventId;
use clams_storage_sqlite::api::StorageError;
use clams_storage_sqlite::api::event_metadata::{EventAnnotationTextError, EventNote};
use serde::Serialize;
use serde_json::{Map, Value};
use thiserror::Error;

use super::{EventAnnotationBatchRequest, EventAnnotationEdit, EventAnnotationError};
use crate::{Engine, EngineRead, WriteMode};

const HYDRATE_CHUNK: usize = 500;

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

#[doc = "Validated transaction labels and line counts parsed from a BIP-329 JSONL document."]
#[non_exhaustive]
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ParsedBip329Labels {
    #[doc = "Total non-blank JSONL lines parsed."]
    pub total_lines: u64,
    #[doc = "Number of `type == \"tx\"` lines parsed."]
    pub tx_records: u64,
    #[doc = "Last-wins map of lowercase 64-hex txid to validated [`EventNote`]."]
    pub tx_labels: BTreeMap<String, EventNote>,
    #[doc = "Number of `type == \"tx\"` lines that replaced an earlier label for the same txid."]
    pub duplicate_tx_lines: u64,
    #[doc = "Number of `type == \"tx\"` lines skipped because `label` was absent, null or whitespace-only."]
    pub skipped_empty_label: u64,
    #[doc = "Number of valid BIP-329 lines skipped because `type` was not `tx`."]
    pub skipped_unsupported_type: u64,
}

#[doc = "How BIP-329 import handles a matched event that already carries a different note."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Bip329OverwritePolicy {
    #[doc = "Keep existing notes and count differing records as skipped."]
    #[default]
    PreserveExisting,
    #[doc = "Replace existing differing notes with the imported BIP-329 label."]
    OverwriteExisting,
}

#[doc = "Options controlling how parsed BIP-329 labels resolve and apply to book events."]
#[non_exhaustive]
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Bip329ImportOptions {
    #[doc = "Optional connection filter narrowing txid resolution."]
    pub connection: Option<ConnectionId>,
    #[doc = "Whether existing differing notes are preserved or overwritten."]
    pub overwrite: Bip329OverwritePolicy,
}

impl Bip329ImportOptions {
    #[doc = "Creates BIP-329 import options for an optional connection filter and overwrite policy."]
    #[must_use]
    pub const fn new(connection: Option<ConnectionId>, overwrite: Bip329OverwritePolicy) -> Self {
        Self {
            connection,
            overwrite,
        }
    }
}

#[doc = "Outcome counts of planning or applying a BIP-329 transaction label import."]
#[non_exhaustive]
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Bip329ImportSummary {
    #[doc = "Total non-blank JSONL lines parsed."]
    pub total_lines: u64,
    #[doc = "Number of `type == \"tx\"` lines parsed."]
    pub tx_records: u64,
    #[doc = "Number of `type == \"tx\"` lines that overwrote an earlier txid in the same input."]
    pub duplicate_tx_lines: u64,
    #[doc = "Number of unique txids matched unambiguously to one retained event."]
    pub matched: u64,
    #[doc = "Number of matched events whose note changed, or would change under dry-run."]
    pub applied: u64,
    #[doc = "Number of matched events that already carried the exact same note."]
    pub unchanged: u64,
    #[doc = "Number of matched events skipped because a different note already existed and overwrite was off."]
    pub skipped_existing: u64,
    #[doc = "Number of unique txids matching no retained event in the book."]
    pub unmatched: u64,
    #[doc = "Number of unique txids matching more than one distinct retained event."]
    pub ambiguous: u64,
    #[doc = "Number of `type == \"tx\"` lines skipped because `label` was empty or absent."]
    pub skipped_empty_label: u64,
    #[doc = "Number of non-`tx` BIP-329 lines skipped."]
    pub skipped_unsupported_type: u64,
}

#[derive(Serialize)]
struct Bip329TxLine<'a> {
    #[serde(rename = "type")]
    record_type: &'static str,
    #[serde(rename = "ref")]
    reference: &'a str,
    label: &'a str,
}

#[doc = "Parses a BIP-329 JSON Lines document into validated transaction labels and summary counts."]
#[doc = ""]
#[doc = "Strips an optional leading UTF-8 BOM, skips blank lines, ignores unknown BIP-329 fields, counts non-`tx` types and empty labels without error,"]
#[doc = "and uses last-wins semantics for duplicate txids in the same input."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Fails fast with a 1-based line number on malformed JSON, non-object records, invalid `type`/`ref`/`label` types, non-hex txids or invalid note text."]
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

pub use clams_storage_sqlite::extract_onchain_txid;

#[doc = "Formats one transaction note as a single compact BIP-329 JSONL record without a trailing newline."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Returns any JSON serialization error."]
pub fn format_bip329_tx_line(txid: &str, note: &EventNote) -> Result<String, serde_json::Error> {
    serde_json::to_string(&Bip329TxLine {
        record_type: "tx",
        reference: txid,
        label: note.as_str(),
    })
}

impl EngineRead<'_> {
    #[doc = "Plans a BIP-329 transaction label import against the current read snapshot without writing."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns annotation validation or storage read errors."]
    pub fn plan_bip329_import(
        &self,
        parsed: &ParsedBip329Labels,
        options: &Bip329ImportOptions,
    ) -> Result<Bip329ImportSummary, EventAnnotationError> {
        let (mut summary, requests) = self.prepare_bip329_import(parsed, options)?;
        let plans = self.plan_event_annotations_batch(&requests)?;
        summary.applied =
            u64::try_from(plans.iter().filter(|plan| plan.changed).count()).unwrap_or(u64::MAX);
        Ok(summary)
    }

    pub(crate) fn prepare_bip329_import(
        &self,
        parsed: &ParsedBip329Labels,
        options: &Bip329ImportOptions,
    ) -> Result<(Bip329ImportSummary, Vec<EventAnnotationBatchRequest>), EventAnnotationError> {
        let mut summary = Bip329ImportSummary {
            total_lines: parsed.total_lines,
            tx_records: parsed.tx_records,
            duplicate_tx_lines: parsed.duplicate_tx_lines,
            skipped_empty_label: parsed.skipped_empty_label,
            skipped_unsupported_type: parsed.skipped_unsupported_type,
            ..Bip329ImportSummary::default()
        };
        let txids: Vec<String> = parsed.tx_labels.keys().cloned().collect();
        let events_by_txid = self.onchain_txid_event_ids_batch(&txids, options.connection)?;
        let mut resolved = BTreeMap::<EventId, EventNote>::new();
        for (txid, note) in &parsed.tx_labels {
            match events_by_txid.get(txid).map(Vec::as_slice) {
                None | Some([]) => summary.unmatched = summary.unmatched.saturating_add(1),
                Some([event_id]) => {
                    summary.matched = summary.matched.saturating_add(1);
                    resolved.insert(event_id.clone(), note.clone());
                }
                Some(_) => summary.ambiguous = summary.ambiguous.saturating_add(1),
            }
        }
        let entries: Vec<(EventId, EventNote)> = resolved.into_iter().collect();
        let mut requests = Vec::new();
        for chunk in entries.chunks(HYDRATE_CHUNK) {
            self.queue_chunk_edits(chunk, options.overwrite, &mut summary, &mut requests)?;
        }
        Ok((summary, requests))
    }

    fn queue_chunk_edits(
        &self,
        chunk: &[(EventId, EventNote)],
        overwrite: Bip329OverwritePolicy,
        summary: &mut Bip329ImportSummary,
        requests: &mut Vec<EventAnnotationBatchRequest>,
    ) -> Result<(), EventAnnotationError> {
        let ids: Vec<EventId> = chunk.iter().map(|(id, _)| id.clone()).collect();
        let current_records = self.event_annotations(&ids)?;
        if current_records.len() != chunk.len() {
            return Err(StorageError::Corruption(
                "BIP-329 annotation read returned a mismatched record count".into(),
            )
            .into());
        }
        for ((event_id, note), current) in chunk.iter().zip(current_records) {
            if current.note.as_deref() == Some(note.as_str()) {
                summary.unchanged = summary.unchanged.saturating_add(1);
            } else if current.note.is_some() && overwrite == Bip329OverwritePolicy::PreserveExisting
            {
                summary.skipped_existing = summary.skipped_existing.saturating_add(1);
            } else {
                requests.push(EventAnnotationBatchRequest::new(
                    event_id.clone(),
                    vec![EventAnnotationEdit::SetNote(note.clone())],
                ));
            }
        }
        Ok(())
    }
}

impl Engine {
    #[doc = "Plans or applies a parsed BIP-329 transaction label import according to `mode`."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns annotation validation or persistence errors."]
    pub fn import_bip329(
        &mut self,
        parsed: &ParsedBip329Labels,
        options: &Bip329ImportOptions,
        mode: WriteMode,
    ) -> Result<Bip329ImportSummary, EventAnnotationError> {
        if matches!(mode, WriteMode::DryRun) {
            return self.read()?.plan_bip329_import(parsed, options);
        }
        let (mut summary, requests) = self.read()?.prepare_bip329_import(parsed, options)?;
        summary.applied = self.edit_event_annotations_batch(&requests)?;
        Ok(summary)
    }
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
    let record_type = required_string(object, line, "type")?;
    let reference = required_string(object, line, "ref")?;
    let label = optional_string(object, line, "label")?;
    if record_type != "tx" {
        parsed.skipped_unsupported_type = parsed.skipped_unsupported_type.saturating_add(1);
        return Ok(());
    }
    parsed.tx_records = parsed.tx_records.saturating_add(1);
    let Some(txid) = normalize_txid(reference) else {
        return Err(Bip329ParseError::InvalidTxid { line });
    };
    let Some(raw_label) = label.filter(|text| !text.trim().is_empty()) else {
        parsed.skipped_empty_label = parsed.skipped_empty_label.saturating_add(1);
        return Ok(());
    };
    let note = EventNote::parse(raw_label)
        .map_err(|source| Bip329ParseError::InvalidLabel { line, source })?;
    if parsed.tx_labels.insert(txid, note).is_some() {
        parsed.duplicate_tx_lines = parsed.duplicate_tx_lines.saturating_add(1);
    }
    Ok(())
}

fn required_string<'a>(
    object: &'a Map<String, Value>,
    line: usize,
    field: &'static str,
) -> Result<&'a str, Bip329ParseError> {
    object
        .get(field)
        .and_then(Value::as_str)
        .ok_or(Bip329ParseError::MissingOrInvalidField {
            line,
            field,
            expected: "a string",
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

fn normalize_txid(raw: &str) -> Option<String> {
    if raw.len() == 64 && raw.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Some(raw.to_ascii_lowercase())
    } else {
        None
    }
}

