#![doc = "Lists retained statement archives for a connection and rolls back individual archives."]

use std::fmt::Write as _;
use std::num::NonZeroU32;

use clams_engine::WriteMode;
use clams_engine::api::PageLimit;
use clams_engine::api::statement::{
    StatementArchiveSummary, StatementDeleteOutcome, StatementDeletionImpact,
};
use clams_ledger::Timestamp;
use serde_json::{Value, json};

use crate::args::connection::imports::{
    DeleteImportArgs, ImportsArgs, ImportsCommand, ListImportsArgs,
};
use crate::presentation;
use crate::storage::{CliResult, Output, output, record_output};
use crate::table;
use crate::write_status::WriteStatus;

const HEADINGS: [&str; 8] = [
    "Archive", "Source", "Imported", "Revision", "Rows", "Events", "Active", "Bytes",
];

pub(super) fn run(args: &ImportsArgs) -> CliResult<Output> {
    match &args.command {
        ImportsCommand::List(list_args) => list(list_args),
        ImportsCommand::Delete(delete_args) => delete(delete_args),
    }
}

fn list(args: &ListImportsArgs) -> CliResult<Output> {
    let rows = NonZeroU32::new(args.limit).ok_or("page limit must be greater than zero")?;
    let cursor = presentation::decode_optional_cursor(args.cursor.as_deref(), "statement archive")?;
    let engine = crate::book::open()?;
    let connection_id = super::selector::resolve_connection(&engine, &args.connection)?;
    let read = engine.read()?;
    let page =
        read.statement_archives_page(connection_id, cursor.as_ref(), PageLimit::new(rows)?)?;
    let mut table_rows = Vec::with_capacity(page.items.len());
    let mut items = Vec::with_capacity(page.items.len());
    for summary in &page.items {
        table_rows.push(human_row(summary));
        items.push(json_item(summary));
    }
    let next = presentation::encode_optional_cursor(page.next.as_ref())?;
    let mut message = table::listing(
        &HEADINGS,
        &table_rows,
        "No statement imports for this connection",
    );
    if let Some(token) = next.as_deref() {
        presentation::push_continuation(&mut message, token);
    }
    output(
        message,
        json!({
            "schema": "clams.connection-imports-list.v1",
            "connection_id": connection_id.to_string(),
            "items": items,
            "next": next,
        }),
    )
}

fn delete(args: &DeleteImportArgs) -> CliResult<Output> {
    let mut engine = crate::book::open()?;
    let connection_id = super::selector::resolve_connection(&engine, &args.connection)?;
    let (label, impact) = {
        let read = engine.read()?;
        let label = read
            .connection_configuration(connection_id)?
            .map(|record| record.configuration.label);
        let impact = read.statement_deletion_impact(connection_id, &args.archive_id)?;
        (label, impact)
    };
    let name = super::delete::display_name(label.as_deref(), connection_id);
    if !args.removal.dry_run && !args.removal.yes {
        engine.delete_statement_archive(connection_id, &args.archive_id, WriteMode::DryRun)?;
        if let Some(found) = impact {
            presentation::notice(&impact_summary(&args.archive_id, &name, found))?;
        }
    }
    presentation::confirm_removal(
        args.removal,
        &format!("deleting statement import {} from {name}", args.archive_id),
    )?;
    let mode = if args.removal.dry_run {
        WriteMode::DryRun
    } else {
        WriteMode::Apply
    };
    let outcome = engine.delete_statement_archive(connection_id, &args.archive_id, mode)?;
    let status = if args.removal.dry_run {
        WriteStatus::DryRun {
            would_change: outcome.changed,
        }
    } else {
        WriteStatus::committed(outcome.changed)
    };
    let impact_counts = impact.unwrap_or_default();
    let message = format_delete_message(&name, status, &outcome, impact_counts)?;
    let next = (!args.removal.dry_run && outcome.changed).then_some("clams journals process");
    record_output(
        message,
        status.with(json!({
            "schema": "clams.connection-imports-delete.v1",
            "connection_id": connection_id.to_string(),
            "archive_id": outcome.archive_id,
            "source": outcome.source,
            "removed_events": outcome.removed_events,
            "reverted_events": outcome.reverted_events,
            "affected_metadata_events": impact_counts.affected_metadata_events,
            "affected_transfer_links": impact_counts.affected_transfer_links,
            "root_revision": outcome.root_revision,
            "next_command": next,
        })),
    )
}

fn human_row(summary: &StatementArchiveSummary) -> Vec<String> {
    vec![
        summary.archive.id.clone(),
        summary.archive.source.clone(),
        human_millis(summary.archive.imported_at_millis),
        summary.revision.0.to_string(),
        summary.row_count.to_string(),
        summary.event_count.to_string(),
        summary.active_event_count.to_string(),
        summary.byte_len.to_string(),
    ]
}

fn json_item(summary: &StatementArchiveSummary) -> Value {
    json!({
        "archive_id": summary.archive.id,
        "source": summary.archive.source,
        "imported_at": crate::display::millis_rfc3339(summary.archive.imported_at_millis),
        "revision": summary.revision,
        "row_count": summary.row_count,
        "event_count": summary.event_count,
        "active_event_count": summary.active_event_count,
        "byte_len": summary.byte_len,
    })
}

fn human_millis(millis: i64) -> String {
    let seconds = millis.div_euclid(1_000);
    let subsec_nanos = u32::try_from(millis.rem_euclid(1_000))
        .unwrap_or(0)
        .saturating_mul(1_000_000);
    match Timestamp::from_timestamp(seconds, subsec_nanos) {
        Some(timestamp) => crate::display::utc(timestamp),
        None => format!("Unix {millis}ms"),
    }
}

fn impact_summary(archive_id: &str, name: &str, impact: StatementDeletionImpact) -> String {
    let mut lines = vec![format!(
        "Deleting statement import {archive_id} from {name} will:"
    )];
    lines.push(format!(
        "  - remove {} event(s) and revert {} superseded event(s)",
        impact.removed_events, impact.reverted_events
    ));
    if impact.affected_metadata_events > 0 {
        lines.push(format!(
            "  - keep metadata on {} removed event(s) (notes, tags or overrides) — inspect orphaned metadata with `clams metadata list --orphaned` after `clams journals process`",
            impact.affected_metadata_events
        ));
    }
    if impact.affected_transfer_links > 0 {
        lines.push(format!(
            "  - affect {} transfer link(s) on removed or reverted events; inspect inactive links with `clams journals transfer list --inactive` after `clams journals process`",
            impact.affected_transfer_links
        ));
    }
    lines.join("\n")
}

fn format_delete_message(
    name: &str,
    status: WriteStatus,
    outcome: &StatementDeleteOutcome,
    impact: StatementDeletionImpact,
) -> CliResult<String> {
    if !outcome.changed {
        let prefix = if matches!(status, WriteStatus::DryRun { .. }) {
            "Dry run: "
        } else {
            ""
        };
        return Ok(format!(
            "{prefix}Statement import {} was not found on {name}; nothing changed.",
            outcome.archive_id
        ));
    }
    if matches!(status, WriteStatus::DryRun { .. }) {
        let mut text = format!(
            "Dry run: statement import {} can be deleted from {name}; nothing was written.",
            outcome.archive_id
        );
        write!(
            text,
            "\n{}",
            impact_summary(&outcome.archive_id, name, impact)
        )?;
        return Ok(text);
    }
    let mut text = format!(
        "Deleted statement import {} from {name} ({} removed, {} reverted). Run clams journals process next.",
        outcome.archive_id, outcome.removed_events, outcome.reverted_events
    );
    if impact.affected_metadata_events > 0 {
        write!(
            text,
            "\nKept metadata on {} removed event(s). After `clams journals process`, inspect orphaned metadata with `clams metadata list --orphaned`.",
            impact.affected_metadata_events
        )?;
    }
    if impact.affected_transfer_links > 0 {
        write!(
            text,
            "\n{} transfer link(s) reference removed or reverted events; inspect them with `clams journals transfer list --inactive` after `clams journals process`.",
            impact.affected_transfer_links
        )?;
    }
    Ok(text)
}
