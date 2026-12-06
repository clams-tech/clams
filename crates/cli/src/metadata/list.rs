#![doc = "Lists filtered event metadata pages and inspects one event's complete metadata."]

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use clams_engine::api::event_metadata::{
    EventMetadataField, EventMetadataFilter, EventMetadataStatus, EventTag,
};
use clams_engine::api::journal::{JournalEvent, JournalReadLimits};
use clams_engine::{EngineRead, JournalGenerationError, ProjectionError};
use clams_ledger::JournalId;
use clams_source::EventId;
use serde_json::json;

use super::cursor::{Cursor, Query};
use super::present::{
    EntryContext, detail_text, entry_json, fields_label, metadata_json, summary_text,
};
use crate::args::metadata::{GetArgs, list::ListArgs};
use crate::connection::selector::resolve_connection;
use crate::storage::{CliResult, Output, output, page_limit, record_output};
use crate::{presentation, table};

pub(super) fn list(args: &ListArgs) -> CliResult<Output> {
    let limit = page_limit(args.limit)?;
    let engine = crate::book::open()?;
    let read = engine.read()?;
    let filter = build_filter(args, &engine)?;
    let query = Query::metadata_list(&filter);
    let cursor = Cursor::decode(&read, query.clone(), args.cursor.as_deref())?;
    let after = cursor
        .as_ref()
        .map(|cursor| EventId::new(cursor.after()))
        .transpose()?;
    let page = read.event_metadata_entries(&filter, after.as_ref(), limit)?;
    let counts = read.event_metadata_counts()?;
    let journals_stale = is_journals_stale(&read)?;
    if journals_stale {
        presentation::notice(
            "Note: journals are stale; run clams journals process first to reflect recent connection changes.",
        )?;
    }
    let contexts = load_entry_contexts(&read, &page.items, journals_stale)?;
    let rows = page
        .items
        .iter()
        .zip(&contexts)
        .map(|(entry, context)| {
            vec![
                entry.status.as_str().to_owned(),
                context.time_display.clone(),
                context.connections.join(", "),
                context.amount_display.clone(),
                fields_label(&entry.metadata),
                summary_text(&entry.metadata),
                entry.metadata.event_id.to_string(),
            ]
        })
        .collect::<Vec<_>>();
    let empty = empty_message(&filter);
    let mut message = table::listing(
        &[
            "Status", "Time", "Wallet", "Amount", "Fields", "Summary", "Event",
        ],
        &rows,
        empty,
    );
    if !presentation::plain() && counts.total > 0 {
        write!(
            message,
            "\n\n{} record(s) total ({} attached, {} orphaned).",
            counts.total, counts.attached, counts.orphaned
        )?;
        if counts.orphaned > 0 && filter.status != Some(EventMetadataStatus::Orphaned) {
            message.push_str(" Run `clams metadata list --orphaned` to inspect orphaned metadata.");
        }
    }
    let next = Cursor::next(&read, query, page.next.map(|id| id.to_string()))?;
    output(
        super::cursor::message(message, next.as_deref()),
        json!({
            "schema": "clams.metadata-list.v1",
            "items": page
                .items
                .iter()
                .zip(&contexts)
                .map(|(entry, context)| entry_json(entry, context))
                .collect::<Vec<_>>(),
            "counts": counts,
            "journals_stale": journals_stale,
            "next": next,
        }),
    )
}

pub(super) fn get(args: &GetArgs) -> CliResult<Output> {
    let engine = crate::book::open()?;
    let read = engine.read()?;
    let event_id = super::resolve::event_id(&read, &args.event_id)?;
    let entry = read.event_metadata_entry(&event_id)?.ok_or_else(|| {
        format!("no saved metadata or retained event found for `{event_id}`; run `clams metadata list` or `clams journals list` to select an event ID")
    })?;
    let journals_stale = is_journals_stale(&read)?;
    if journals_stale {
        presentation::notice(
            "Note: journals are stale; run clams journals process first to reflect recent connection changes.",
        )?;
    }
    let mut map = metadata_json(&entry.metadata);
    map.insert("schema".to_owned(), json!("clams.metadata-get.v1"));
    map.insert("status".to_owned(), json!(entry.status.as_str()));
    map.insert("journals_stale".to_owned(), json!(journals_stale));
    map.insert(
        "journal_ids".to_owned(),
        json!(
            entry
                .journal_ids
                .iter()
                .map(clams_ledger::JournalId::as_str)
                .collect::<Vec<_>>()
        ),
    );
    record_output(detail_text(&read, &entry)?, serde_json::Value::Object(map))
}

fn build_filter(args: &ListArgs, engine: &clams_engine::Engine) -> CliResult<EventMetadataFilter> {
    let status = if args.orphaned {
        Some(EventMetadataStatus::Orphaned)
    } else if args.attached {
        Some(EventMetadataStatus::Attached)
    } else {
        None
    };
    let mut tags = args
        .tags
        .iter()
        .map(|tag| EventTag::parse(tag).map(|parsed| parsed.as_str().to_owned()))
        .collect::<Result<Vec<_>, _>>()?;
    tags.sort();
    tags.dedup();
    let mut fields: Vec<EventMetadataField> = args.fields.iter().copied().map(Into::into).collect();
    fields.sort();
    fields.dedup();
    let connection_id = args
        .connection
        .as_deref()
        .map(|selector| resolve_connection(engine, selector))
        .transpose()?;
    let note_contains = args.note_contains.clone();
    if note_contains.as_ref().is_some_and(String::is_empty) {
        return Err("--note-contains must not be empty".into());
    }
    Ok(EventMetadataFilter {
        status,
        tags,
        fields,
        connection_id,
        note_contains,
    })
}

const fn empty_message(filter: &EventMetadataFilter) -> &'static str {
    match filter.status {
        Some(EventMetadataStatus::Orphaned) => "No orphaned metadata records match these filters.",
        Some(EventMetadataStatus::Attached) => "No attached metadata records match these filters.",
        Some(_) | None => "No event metadata records match these filters.",
    }
}

fn is_journals_stale(read: &EngineRead<'_>) -> CliResult<bool> {
    match read.fresh_generation() {
        Ok(_) | Err(ProjectionError::Generation(JournalGenerationError::Missing)) => Ok(false),
        Err(ProjectionError::Generation(JournalGenerationError::Stale)) => Ok(true),
        Err(error) => Err(error.into()),
    }
}

fn load_entry_contexts(
    read: &EngineRead<'_>,
    entries: &[clams_engine::api::event_metadata::EventMetadataEntry],
    journals_stale: bool,
) -> CliResult<Vec<EntryContext>> {
    if journals_stale {
        return Ok(entries.iter().map(|_| EntryContext::default()).collect());
    }
    let ids: Vec<JournalId> = entries
        .iter()
        .filter_map(|entry| entry.journal_ids.first().cloned())
        .collect();
    if ids.is_empty() {
        return Ok(entries.iter().map(|_| EntryContext::default()).collect());
    }
    let reader = match read.journals(JournalReadLimits::default()) {
        Ok(reader) => reader,
        Err(clams_engine::JournalReadError::Selection(ProjectionError::Generation(
            JournalGenerationError::Missing | JournalGenerationError::Stale,
        ))) => {
            return Ok(entries.iter().map(|_| EntryContext::default()).collect());
        }
        Err(error) => return Err(error.into()),
    };
    let mut loaded: BTreeMap<JournalId, JournalEvent> = BTreeMap::new();
    for item in reader.get_many(&ids)? {
        if let Some(event) = item.event {
            loaded.insert(item.requested_id, event);
        }
    }
    let mut cache = crate::journals::LabelCache::new(read)?;
    let mut contexts = Vec::with_capacity(entries.len());
    for entry in entries {
        let Some(event) = entry.journal_ids.first().and_then(|id| loaded.get(id)) else {
            contexts.push(EntryContext::default());
            continue;
        };
        let conn_ids: BTreeSet<_> = event
            .journal
            .postings()
            .iter()
            .map(clams_ledger::Posting::connection_id)
            .collect();
        let connections = conn_ids
            .into_iter()
            .map(|id| cache.connection(read, id))
            .collect::<CliResult<Vec<_>>>()?;
        let net = crate::journals::journal_net_amounts(read, &mut cache, event)?;
        contexts.push(EntryContext {
            timestamp: Some(event.journal.timestamp().to_rfc3339()),
            time_display: crate::display::utc(event.journal.timestamp()),
            connections,
            amount_display: crate::journals::net_display_cell(&net),
            net_amounts: crate::journals::net_to_json(&net),
        });
    }
    Ok(contexts)
}
