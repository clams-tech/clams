#![doc = "Lists, renames and deletes tags across every event in the book."]

use clams_engine::api::event_metadata::{EventTag, EventTagEdit};
use serde_json::json;

use super::cursor::{Cursor, Query};
use crate::args::metadata::tag::{TagCommand, TagPageArgs};
use crate::storage::{CliResult, Output, output, page_limit, record_output};
use crate::table;
use crate::write_status::WriteStatus;

pub(super) fn run(command: TagCommand) -> CliResult<Output> {
    match command {
        TagCommand::List(args) => list(&args),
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
    }
}

fn edit_everywhere(edit: &EventTagEdit, dry_run: bool) -> CliResult<Output> {
    let mut engine = crate::book::open()?;
    let mode = if dry_run {
        clams_engine::api::WriteMode::DryRun
    } else {
        clams_engine::api::WriteMode::Apply
    };
    let counts = engine.edit_event_tag(edit, mode)?;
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
            json!({
                "schema": "clams.metadata-tag-rename.v1",
                "from": from.as_str(),
                "to": to.as_str(),
                "events": counts.events,
                "merged": counts.merged,
            }),
        ),
        EventTagEdit::Delete(tag) => (
            format!(
                "Tag `{tag}` deleted: {}; {} events",
                status.as_str(),
                counts.events
            ),
            json!({
                "schema": "clams.metadata-tag-delete.v1",
                "tag": tag.as_str(),
                "events": counts.events,
            }),
        ),
        _ => return Err("unsupported event tag edit".into()),
    };
    record_output(message, status.with(value))
}

fn list(args: &TagPageArgs) -> CliResult<Output> {
    let limit = page_limit(args.limit)?;
    let engine = crate::book::open()?;
    let read = engine.read()?;
    let cursor = Cursor::decode(&read, Query::TagList, args.cursor.as_deref())?;
    let page = read.event_tags(cursor.as_ref().map(Cursor::after), limit)?;
    let rows = page
        .items
        .iter()
        .map(|usage| {
            vec![
                usage.tag.clone(),
                usage.record_count.to_string(),
                usage.orphaned_count.to_string(),
            ]
        })
        .collect::<Vec<_>>();
    let message = table::listing(
        &["Tag", "Events", "Orphaned"],
        &rows,
        "No tags are in use on this page.",
    );
    let next = Cursor::next(&read, Query::TagList, page.next)?;
    output(
        super::cursor::message(message, next.as_deref()),
        json!({
            "schema": "clams.metadata-tag-list.v1",
            "items": page.items.iter().map(|usage| json!({
                "tag": usage.tag,
                "record_count": usage.record_count,
                "orphaned_count": usage.orphaned_count,
            })).collect::<Vec<_>>(),
            "next": next,
        }),
    )
}
