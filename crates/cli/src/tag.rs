#![doc = "Renames or deletes a tag on every event and renders one page of tags, tagged events or orphan annotations."]

mod cursor;

use clams_engine::{LocalEngine, LocalEngineFactory};
use clams_source::EventId;
use clams_storage_sqlite::api::event_metadata::{EventTag, EventTagEdit};
use serde_json::json;

use crate::{
    args::tag::{GetTagArgs, TagCommand, TagPageArgs},
    storage::{CliResult, Output, output, page_limit, record_output},
    table,
    write_status::WriteStatus,
};
use cursor::{Cursor, Query};

pub(crate) fn run(command: TagCommand) -> CliResult<Output> {
    match command {
        TagCommand::Rename(args) => {
            let from = EventTag::parse(&args.from)?;
            let to = EventTag::parse(&args.to)?;
            crate::presentation::confirm_removal(
                args.removal,
                &format!("renaming tag {from} to {to} on every event, merging memberships"),
            )?;
            edit_everywhere(&EventTagEdit::Rename { from, to }, args.removal.dry_run)
        }
        TagCommand::Delete(args) => {
            let tag = EventTag::parse(&args.tag)?;
            crate::presentation::confirm_removal(
                args.removal,
                &format!("deleting tag {tag} from every event"),
            )?;
            edit_everywhere(&EventTagEdit::Delete(tag), args.removal.dry_run)
        }
        TagCommand::List(args) => list(&args),
        TagCommand::Get(args) => get(&args),
        TagCommand::Orphans(args) => orphans(&args),
    }
}

fn edit_everywhere(edit: &EventTagEdit, dry_run: bool) -> CliResult<Output> {
    let mut engine = LocalEngine::open(&crate::args::data_root(), &LocalEngineFactory::default())?;
    let counts = engine.edit_event_tag(edit, dry_run)?;
    let changed = counts.events > 0;
    let status = if dry_run {
        WriteStatus::DryRun {
            would_change: changed,
        }
    } else {
        WriteStatus::committed(changed)
    };
    let (message, value) = match edit {
        EventTagEdit::Rename { from, to } => (
            format!(
                "Tag `{from}` renamed to `{to}`: {}; {} events, {} merged",
                status.as_str(),
                counts.events,
                counts.merged
            ),
            json!({"schema":"clams.tag-rename.v1", "from":from.as_str(), "to":to.as_str(), "events":counts.events, "merged":counts.merged}),
        ),
        EventTagEdit::Delete(tag) => (
            format!(
                "Tag `{tag}` deleted: {}; {} events",
                status.as_str(),
                counts.events
            ),
            json!({"schema":"clams.tag-delete.v1", "tag":tag.as_str(), "events":counts.events}),
        ),
    };
    record_output(message, status.with(value))
}

fn list(args: &TagPageArgs) -> CliResult<Output> {
    let limit = page_limit(args.limit)?;
    let engine = LocalEngine::open(&crate::args::data_root(), &LocalEngineFactory::default())?;
    let read = engine.read()?;
    let cursor = Cursor::decode(&read, Query::List, args.cursor.as_deref())?;
    let page = read.event_tags(cursor.as_ref().map(Cursor::after), limit)?;
    let rows = page
        .items
        .iter()
        .map(|usage| vec![usage.tag.clone(), usage.record_count.to_string()])
        .collect::<Vec<_>>();
    let message = if rows.is_empty() {
        "No tags are in use on this page.".to_owned()
    } else {
        table::render(&["TAG", "EVENTS"], &rows)
    };
    let next = Cursor::next(&read, Query::List, page.next)?;
    output(
        cursor::message(message, next.as_ref())?,
        json!({"schema":"clams.tag-list.v1", "tags":page.items.iter().map(|usage| json!({"tag":usage.tag, "record_count":usage.record_count})).collect::<Vec<_>>(), "next":next}),
    )
}

fn get(args: &GetTagArgs) -> CliResult<Output> {
    let tag = EventTag::parse(&args.tag)?;
    let limit = page_limit(args.page.limit)?;
    let query = Query::Get {
        tag: tag.as_str().to_owned(),
    };
    let engine = LocalEngine::open(&crate::args::data_root(), &LocalEngineFactory::default())?;
    let read = engine.read()?;
    let cursor = Cursor::decode(&read, query.clone(), args.page.cursor.as_deref())?;
    let after = cursor
        .as_ref()
        .map(|cursor| EventId::new(cursor.after()))
        .transpose()?;
    let page = read.tagged_events(&tag, after.as_ref(), limit)?;
    let rows = page
        .items
        .iter()
        .map(|event| {
            vec![
                event.event_id.to_string(),
                if event.retained {
                    "yes".to_owned()
                } else {
                    "no".to_owned()
                },
                event
                    .journal_ids
                    .iter()
                    .map(clams_ledger::JournalId::as_str)
                    .collect::<Vec<_>>()
                    .join(", "),
            ]
        })
        .collect::<Vec<_>>();
    let message = if rows.is_empty() {
        format!("No events carry tag `{tag}` on this page.")
    } else {
        format!(
            "Tag: {tag}\n{}",
            table::render(&["EVENT", "RETAINED", "JOURNALS"], &rows)
        )
    };
    let generation = read.active_generation()?;
    let associations = generation.as_ref().map_or_else(
        || "No journal generation has been published.".to_owned(),
        |generation| {
            format!(
                "Journal associations are from published generation {}.",
                generation.generation.0
            )
        },
    );
    let next = Cursor::next(&read, query, page.next.map(|id| id.to_string()))?;
    output(
        cursor::message(format!("{message}\n{associations}"), next.as_ref())?,
        json!({"schema":"clams.tag-get.v1", "tag":tag.as_str(), "events":page.items, "generation":generation, "next":next}),
    )
}

fn orphans(args: &TagPageArgs) -> CliResult<Output> {
    let limit = page_limit(args.limit)?;
    let engine = LocalEngine::open(&crate::args::data_root(), &LocalEngineFactory::default())?;
    let read = engine.read()?;
    let cursor = Cursor::decode(&read, Query::Orphans, args.cursor.as_deref())?;
    let after = cursor
        .as_ref()
        .map(|cursor| EventId::new(cursor.after()))
        .transpose()?;
    let page = read.orphaned_event_metadata(after.as_ref(), limit)?;
    let message = if page.orphaned.is_empty() {
        "No orphaned annotations were found on this scan page.".to_owned()
    } else {
        page.orphaned
            .iter()
            .map(|record| {
                format!(
                    "{}  tags: [{}]  note: {}",
                    record.event_id,
                    record.tags.join(", "),
                    record.note.as_deref().unwrap_or("none")
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    let next = Cursor::next(&read, Query::Orphans, page.next.map(|id| id.to_string()))?;
    output(
        cursor::message(message, next.as_ref())?,
        json!({"schema":"clams.tag-orphans.v1", "orphaned":page.orphaned.iter().map(crate::event::metadata_json).collect::<Vec<_>>(), "scanned":page.scanned, "next":next}),
    )
}
