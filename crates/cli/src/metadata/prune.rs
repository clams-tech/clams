#![doc = "Safely prunes all orphaned event metadata records after previewing and confirming."]

use std::fmt::Write as _;

use clams_engine::PruneMode;
use serde_json::json;

use super::present::{fields_label, metadata_json, summary_text};
use crate::args::metadata::PruneArgs;
use crate::storage::{CliResult, Output, record_output};
use crate::table;
use crate::write_status::WriteStatus;

pub(super) fn run(args: &PruneArgs) -> CliResult<Output> {
    let mut engine = crate::book::open()?;
    let preview = engine.prune_orphaned_event_metadata(PruneMode::Preview)?;
    let count = preview.removed.len();
    if args.removal.dry_run {
        return render(
            WriteStatus::DryRun {
                would_change: count > 0,
            },
            &preview,
        );
    }
    if count == 0 {
        return render(WriteStatus::Unchanged, &preview);
    }
    crate::presentation::confirm_removal(
        args.removal,
        &format!("pruning orphaned metadata on {count} event(s)"),
    )?;
    let committed = engine.prune_orphaned_event_metadata(PruneMode::Apply)?;
    render(
        WriteStatus::committed(!committed.removed.is_empty()),
        &committed,
    )
}

fn render(
    status: WriteStatus,
    outcome: &clams_storage_sqlite::api::event_metadata::PruneOrphansOutcome,
) -> CliResult<Output> {
    let count = outcome.removed.len();
    let mut message = match status {
        WriteStatus::DryRun {
            would_change: false,
        } => "Dry run: no orphaned metadata records to prune.".to_owned(),
        WriteStatus::DryRun { would_change: true } => {
            format!(
                "Dry run: would prune orphaned metadata on {count} event(s); nothing was written."
            )
        }
        WriteStatus::Unchanged => "No orphaned metadata records to prune.".to_owned(),
        WriteStatus::Applied => format!("Pruned orphaned metadata on {count} event(s)."),
    };
    if !outcome.removed.is_empty() {
        let rows = outcome
            .removed
            .iter()
            .map(|record| {
                vec![
                    record.event_id.to_string(),
                    fields_label(record),
                    summary_text(record),
                ]
            })
            .collect::<Vec<_>>();
        write!(
            message,
            "\n\n{}",
            table::render(&["Event", "Fields", "Summary"], &rows)
        )?;
    }
    record_output(
        message,
        status.with(json!({
            "schema": "clams.metadata-prune.v1",
            "removed_count": count,
            "removed": outcome.removed.iter().map(metadata_json).collect::<Vec<_>>(),
            "root_revision": outcome.revision.0,
        })),
    )
}
