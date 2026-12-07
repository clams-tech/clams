#![doc = "Bulk metadata application over journal filter criteria with dry-run preview."]

use std::collections::BTreeSet;

use clams_engine::api::journal::JournalReadLimits;
use clams_engine::{Engine, EventAnnotationBatchRequest, EventAnnotationEdit};
use clams_source::EventId;
use serde_json::json;

use crate::args::metadata::edit::SetArgs;
use crate::storage::{CliResult, Output, record_output};
use crate::write_status::WriteStatus;

#[doc = "Whole journals scanned per page when collecting bulk metadata edits."]
const BULK_PAGE_JOURNALS: u64 = 500;

pub(super) fn run(
    engine: &mut Engine,
    args: &SetArgs,
    edits: &[EventAnnotationEdit],
) -> CliResult<Output> {
    let (matched_journals, matched_events) = collect_events(engine, args)?;
    let matched_event_count = u64::try_from(matched_events.len())?;
    let requests: Vec<EventAnnotationBatchRequest> = matched_events
        .iter()
        .map(|event_id| EventAnnotationBatchRequest::new(event_id.clone(), edits.to_vec()))
        .collect();
    let changed_events = if args.dry_run {
        let plans = engine.read()?.plan_event_annotations_batch(&requests)?;
        u64::try_from(plans.iter().filter(|plan| plan.changed).count())?
    } else {
        engine.edit_event_annotations_batch(&requests)?
    };
    let status = if args.dry_run {
        WriteStatus::DryRun {
            would_change: changed_events > 0,
        }
    } else {
        WriteStatus::committed(changed_events > 0)
    };
    let action = match status {
        WriteStatus::DryRun { .. } => "dry run",
        WriteStatus::Applied => "applied",
        WriteStatus::Unchanged => "unchanged",
    };
    let message = format!(
        "Metadata bulk set ({action}): matched {matched_journals} journal(s) across {matched_event_count} event(s) ({changed_events} event(s) changed)"
    );
    let value = status.with(json!({
        "schema": "clams.metadata-set-bulk.v1",
        "matched_journals": matched_journals,
        "matched_events": matched_event_count,
        "changed_events": changed_events,
    }));
    record_output(message, value)
}

fn collect_events(engine: &Engine, args: &SetArgs) -> CliResult<(u64, BTreeSet<EventId>)> {
    let read = engine.read()?;
    let criteria = args.filters.to_journal_criteria();
    let mut query = crate::journals::selection_with_account(
        &criteria,
        args.filters.account.as_deref(),
        engine,
        &read,
    )?;
    query.excluded = args.filters.excluded.into();
    let limits = JournalReadLimits {
        max_journals: BULK_PAGE_JOURNALS,
        ..JournalReadLimits::default()
    };
    let journals = read.journals(limits)?;
    let mut matched_journals: u64 = 0;
    let mut events = BTreeSet::new();
    loop {
        let page = journals.page(&query)?;
        for event in &page.items {
            matched_journals = matched_journals.saturating_add(1);
            events.insert(event.metadata.event_id.clone());
        }
        let Some(next) = page.next else {
            break;
        };
        query.after = Some(next);
    }
    Ok((matched_journals, events))
}
