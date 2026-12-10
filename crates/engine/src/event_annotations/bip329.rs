#![doc = "BIP-329 wallet transaction label parsing, formatting and batch annotation import."]

use std::collections::{BTreeMap, BTreeSet};

use clams_ledger::ConnectionId;
use clams_source::EventId;
use clams_storage_sqlite::api::StorageError;
use clams_storage_sqlite::api::event_metadata::EventNote;

use super::{EventAnnotationBatchRequest, EventAnnotationEdit, EventAnnotationError};
use crate::{Engine, EngineRead, WriteMode};

mod origin;
mod origin_descriptor;
mod parse;

use origin::{OriginMatch, resolve_origin_labels};
pub use parse::{
    Bip329FormatError, Bip329ParseError, ParsedBip329Labels, format_bip329_tx_line,
    parse_bip329_jsonl,
};

const HYDRATE_CHUNK: usize = 500;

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
    #[doc = "Number of `type == \"tx\"` lines that overwrote an earlier txid and origin in the same input."]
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
    #[doc = "Number of unique txids matching more than one distinct retained event or conflicting origins."]
    pub ambiguous: u64,
    #[doc = "Number of `type == \"tx\"` lines skipped because `label` was empty or absent."]
    pub skipped_empty_label: u64,
    #[doc = "Number of non-`tx` BIP-329 lines skipped."]
    pub skipped_unsupported_type: u64,
}

pub use clams_storage_sqlite::extract_onchain_txid;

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
        let txids: Vec<String> = parsed.tx_origin_labels.keys().cloned().collect();
        let events_by_txid = self.onchain_txid_event_ids_batch(&txids, options.connection)?;
        let resolved = self.resolve_matched_events(
            &parsed.tx_origin_labels,
            &events_by_txid,
            options.connection,
            &mut summary,
        )?;
        let entries: Vec<(EventId, EventNote)> = resolved.into_iter().collect();
        let mut requests = Vec::new();
        for chunk in entries.chunks(HYDRATE_CHUNK) {
            self.queue_chunk_edits(chunk, options.overwrite, &mut summary, &mut requests)?;
        }
        Ok((summary, requests))
    }

    fn resolve_matched_events(
        &self,
        tx_groups: &BTreeMap<String, BTreeMap<Option<String>, EventNote>>,
        events_by_txid: &BTreeMap<String, Vec<EventId>>,
        connection_filter: Option<ConnectionId>,
        summary: &mut Bip329ImportSummary,
    ) -> Result<BTreeMap<EventId, EventNote>, StorageError> {
        let candidate_events: Vec<EventId> = events_by_txid
            .values()
            .flatten()
            .cloned()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let candidate_origins =
            self.load_candidate_origins(&candidate_events, connection_filter)?;
        let mut resolved = BTreeMap::<EventId, EventNote>::new();
        for (txid, origin_labels) in tx_groups {
            let candidates = events_by_txid.get(txid).map_or(&[][..], Vec::as_slice);
            match select_event_for_txid(
                candidates,
                origin_labels,
                connection_filter,
                &candidate_origins,
            ) {
                TxResolution::Unmatched => summary.unmatched = summary.unmatched.saturating_add(1),
                TxResolution::Ambiguous => summary.ambiguous = summary.ambiguous.saturating_add(1),
                TxResolution::Matched(event_id, note) => {
                    summary.matched = summary.matched.saturating_add(1);
                    resolved.insert(event_id, note);
                }
            }
        }
        Ok(resolved)
    }

    fn load_candidate_origins(
        &self,
        candidate_events: &[EventId],
        connection_filter: Option<ConnectionId>,
    ) -> Result<CandidateOrigins, StorageError> {
        if let Some(connection_id) = connection_filter {
            let origin = self.connection_bip329_origin(connection_id)?;
            return Ok(CandidateOrigins {
                event_connections: BTreeMap::new(),
                connection_origins: BTreeMap::from([(connection_id, origin)]),
            });
        }
        let event_connections = self.event_connection_ids_batch(candidate_events)?;
        let unique_connections: Vec<ConnectionId> = event_connections
            .values()
            .flatten()
            .copied()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let connection_origins = self.connection_bip329_origins_map(&unique_connections)?;
        Ok(CandidateOrigins {
            event_connections,
            connection_origins,
        })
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

struct CandidateOrigins {
    event_connections: BTreeMap<EventId, Vec<ConnectionId>>,
    connection_origins: BTreeMap<ConnectionId, Option<String>>,
}

enum TxResolution {
    Unmatched,
    Ambiguous,
    Matched(EventId, EventNote),
}

fn select_event_for_txid(
    candidates: &[EventId],
    origin_labels: &BTreeMap<Option<String>, EventNote>,
    connection_filter: Option<ConnectionId>,
    candidate_origins: &CandidateOrigins,
) -> TxResolution {
    let mut matched = None;
    for event_id in candidates {
        let origins = candidate_connection_origins(event_id, connection_filter, candidate_origins);
        match resolve_origin_labels(origin_labels, &origins) {
            OriginMatch::NoMatch => {}
            OriginMatch::Ambiguous => return TxResolution::Ambiguous,
            OriginMatch::Matched(note) => {
                if matched.replace((event_id.clone(), note)).is_some() {
                    return TxResolution::Ambiguous;
                }
            }
        }
    }
    matched.map_or(TxResolution::Unmatched, |(event_id, note)| {
        TxResolution::Matched(event_id, note)
    })
}

fn candidate_connection_origins<'a>(
    event_id: &EventId,
    connection_filter: Option<ConnectionId>,
    candidate_origins: &'a CandidateOrigins,
) -> Vec<Option<&'a str>> {
    if let Some(connection_id) = connection_filter {
        let origin = candidate_origins
            .connection_origins
            .get(&connection_id)
            .and_then(Option::as_deref);
        return vec![origin];
    }
    candidate_origins
        .event_connections
        .get(event_id)
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .map(|connection_id| {
            candidate_origins
                .connection_origins
                .get(connection_id)
                .and_then(Option::as_deref)
        })
        .collect()
}

