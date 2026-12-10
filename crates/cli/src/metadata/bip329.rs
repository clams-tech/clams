#![doc = "Imports and exports BIP-329 wallet transaction labels mapped to on-chain event notes."]

use std::{
    io::{self, Write},
    path::Path,
};

use clams_engine::api::{
    PageLimit,
    event_metadata::{
        EventMetadataField, EventMetadataFilter, EventMetadataStatus, EventNote, EventTag,
    },
};
use clams_engine::report_file::ReportFileRequest;
use clams_engine::{
    Bip329ImportOptions, Bip329OverwritePolicy, EngineRead, JournalGenerationError,
    ProjectionError, WriteMode, extract_onchain_txid, format_bip329_tx_line, parse_bip329_jsonl,
};
use serde_json::json;

use crate::args::metadata::bip329::{Bip329Command, Bip329ExportArgs, Bip329ImportArgs};
use crate::connection::selector::resolve_connection;
use crate::presentation;
use crate::storage::{CliResult, Output, record_output};
use crate::write_status::WriteStatus;

#[doc = "Maximum UTF-8 payload size (64 MiB) shared by `clams metadata bip329 import` and `export` so every exported file is guaranteed importable."]
const MAX_BIP329_BYTES: usize = 64 * 1024 * 1024;

pub(super) fn run(command: Bip329Command) -> CliResult<Output> {
    match command {
        Bip329Command::Import(args) => import(&args),
        Bip329Command::Export(args) => export(&args),
    }
}

fn import(args: &Bip329ImportArgs) -> CliResult<Output> {
    let mut engine = crate::book::open()?;
    let input = read_bip329_input(&args.input)?;
    let parsed = parse_bip329_jsonl(&input)?;
    let connection = args
        .connection
        .as_deref()
        .map(|selector| resolve_connection(&engine, selector))
        .transpose()?;
    warn_if_journals_unready(&engine.read()?)?;
    let overwrite = if args.overwrite {
        Bip329OverwritePolicy::OverwriteExisting
    } else {
        Bip329OverwritePolicy::PreserveExisting
    };
    let mode = if args.dry_run {
        WriteMode::DryRun
    } else {
        WriteMode::Apply
    };
    let options = Bip329ImportOptions::new(connection, overwrite);
    let summary = engine.import_bip329(&parsed, &options, mode)?;
    let status = if args.dry_run {
        WriteStatus::DryRun {
            would_change: summary.applied > 0,
        }
    } else {
        WriteStatus::committed(summary.applied > 0)
    };
    let action = match status {
        WriteStatus::DryRun { .. } => "dry run",
        WriteStatus::Applied => "applied",
        WriteStatus::Unchanged => "unchanged",
    };
    let message = format!(
        "BIP-329 import ({action}): {} applied, {} unchanged, {} existing skipped, {} unmatched, {} ambiguous ({} tx record(s) from {} line(s))",
        summary.applied,
        summary.unchanged,
        summary.skipped_existing,
        summary.unmatched,
        summary.ambiguous,
        summary.tx_records,
        summary.total_lines,
    );
    let value = status.with(json!({
        "schema": "clams.metadata-bip329-import.v1",
        "total_lines": summary.total_lines,
        "tx_records": summary.tx_records,
        "duplicate_tx_lines": summary.duplicate_tx_lines,
        "matched": summary.matched,
        "applied": summary.applied,
        "unchanged": summary.unchanged,
        "skipped_existing": summary.skipped_existing,
        "unmatched": summary.unmatched,
        "ambiguous": summary.ambiguous,
        "skipped_empty_label": summary.skipped_empty_label,
        "skipped_unsupported_type": summary.skipped_unsupported_type,
    }));
    record_output(message, value)
}

struct ExportCounts {
    exported_count: u64,
    skipped_non_tx: u64,
}

fn export(args: &Bip329ExportArgs) -> CliResult<Output> {
    let engine = crate::book::open()?;
    let read = engine.read()?;
    let filter = build_export_filter(args, &engine)?;
    warn_if_journals_unready(&read)?;
    let target = presentation::OutputTarget::prepare(&args.output)?;
    let max_bytes = u64::try_from(MAX_BIP329_BYTES)?;
    let mut counts = ExportCounts {
        exported_count: 0,
        skipped_non_tx: 0,
    };
    let publication = read.publish_report_file(
        &ReportFileRequest::new(target.path().to_path_buf(), uuid::Uuid::new_v4(), max_bytes),
        |writer| stream_bip329_jsonl(&read, &filter, writer, &mut counts),
    )?;
    let shown = target.commit()?;
    let preserved = publication
        .preserved_previous
        .as_deref()
        .map_or_else(String::new, |path| {
            format!("; preserved previous output at {}", path.display())
        });
    let message = format!(
        "Exported {} BIP-329 label(s) ({} non-tx skipped, {} bytes) to {}{preserved}",
        counts.exported_count,
        counts.skipped_non_tx,
        publication.file_bytes,
        shown.display(),
    );
    let mut result = record_output(
        message,
        json!({
            "schema": "clams.metadata-bip329-export.v1",
            "destination": shown,
            "exported_count": counts.exported_count,
            "skipped_non_tx": counts.skipped_non_tx,
            "file_bytes": publication.file_bytes,
            "preserved_previous": publication.preserved_previous,
        }),
    )?;
    result.status_on_stderr = shown == Path::new("-");
    Ok(result)
}

fn read_bip329_input(path: &Path) -> CliResult<String> {
    let limit = u64::try_from(MAX_BIP329_BYTES)?.saturating_add(1);
    let bytes = presentation::read_up_to(path, limit).map_err(crate::failure::context(format!(
        "cannot read BIP-329 input `{}`",
        path.display()
    )))?;
    if bytes.len() > MAX_BIP329_BYTES {
        return Err(
            format!("BIP-329 input exceeds the {MAX_BIP329_BYTES}-byte input limit").into(),
        );
    }
    String::from_utf8(bytes)
        .map_err(|error| format!("BIP-329 input is not valid UTF-8: {error}").into())
}

fn build_export_filter(
    args: &Bip329ExportArgs,
    engine: &clams_engine::Engine,
) -> CliResult<EventMetadataFilter> {
    let mut tags = args
        .tags
        .iter()
        .map(|tag| EventTag::parse(tag).map(|parsed| parsed.as_str().to_owned()))
        .collect::<Result<Vec<_>, _>>()?;
    tags.sort();
    tags.dedup();
    let connection_id = args
        .connection
        .as_deref()
        .map(|selector| resolve_connection(engine, selector))
        .transpose()?;
    Ok(EventMetadataFilter {
        status: Some(EventMetadataStatus::Attached),
        tags,
        fields: vec![EventMetadataField::Note],
        connection_id,
        note_contains: None,
    })
}

fn stream_bip329_jsonl(
    read: &clams_engine::EngineRead<'_>,
    filter: &EventMetadataFilter,
    writer: &mut dyn Write,
    counts: &mut ExportCounts,
) -> io::Result<()> {
    let mut buffered = io::BufWriter::new(writer);
    let mut after = None;
    loop {
        let page = read
            .event_metadata_entries(filter, after.as_ref(), PageLimit::default())
            .map_err(io::Error::other)?;
        let onchain_ids: Vec<_> = page
            .items
            .iter()
            .filter(|entry| {
                entry.metadata.note.is_some()
                    && extract_onchain_txid(&entry.metadata.event_id).is_some()
            })
            .map(|entry| entry.metadata.event_id.clone())
            .collect();
        let origins = read
            .event_bip329_origins(&onchain_ids)
            .map_err(io::Error::other)?;
        for entry in &page.items {
            let Some(raw_note) = entry.metadata.note.as_deref() else {
                continue;
            };
            let Some(txid) = extract_onchain_txid(&entry.metadata.event_id) else {
                counts.skipped_non_tx = counts.skipped_non_tx.saturating_add(1);
                continue;
            };
            let note = EventNote::parse(raw_note).map_err(io::Error::other)?;
            let origin = origins.get(&entry.metadata.event_id).map(String::as_str);
            let line = format_bip329_tx_line(txid, &note, origin).map_err(io::Error::other)?;
            writeln!(buffered, "{line}")?;
            counts.exported_count = counts.exported_count.saturating_add(1);
        }
        let Some(next) = page.next else {
            break;
        };
        after = Some(next);
    }
    buffered.flush()
}

fn warn_if_journals_unready(read: &EngineRead<'_>) -> CliResult<()> {
    match read.fresh_generation() {
        Ok(_) => Ok(()),
        Err(ProjectionError::Generation(JournalGenerationError::Missing)) => {
            presentation::notice(
                "Note: no journals have been processed yet; run clams journals process first to reflect synced connections.",
            )?;
            Ok(())
        }
        Err(ProjectionError::Generation(JournalGenerationError::Stale)) => {
            presentation::notice(
                "Note: journals are stale; run clams journals process first to reflect recent connection changes.",
            )?;
            Ok(())
        }
        Err(error) => Err(error.into()),
    }
}
