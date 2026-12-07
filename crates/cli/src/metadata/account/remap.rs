#![doc = "Bulk-remaps posting lines matching an effective account and journal filters to a live destination account."]

use std::collections::BTreeMap;

use clams_engine::api::journal::JournalReadLimits;
use clams_engine::{Engine, EventAnnotationBatchRequest, EventAnnotationEdit, adjusted_journal};
use clams_ledger::{AccountId, Timestamp};
use clams_source::EventId;
use serde_json::json;

use crate::args::metadata::account::RemapAccountArgs;
use crate::storage::{CliResult, Output, record_output};
use crate::write_status::WriteStatus;

#[doc = "Whole journals scanned per page when collecting bulk account-remap edits."]
const REMAP_PAGE_JOURNALS: u64 = 500;

struct RemapPlan {
    from_id: AccountId,
    from_label: String,
    to_id: AccountId,
    to_label: String,
    matched_journals: u64,
    matched_postings: u64,
    edits_by_event: BTreeMap<EventId, Vec<EventAnnotationEdit>>,
}

pub(super) fn run(args: &RemapAccountArgs) -> CliResult<Output> {
    let mut engine = crate::book::open()?;
    let changed_at = crate::display::now_timestamp();
    let plan = collect_plan(&engine, args, changed_at)?;
    let warning = engine
        .read()?
        .account_remap_warning(plan.from_id, plan.to_id)?;
    let warnings: Vec<String> = warning.into_iter().collect();
    let matched_events = u64::try_from(plan.edits_by_event.len())?;
    let changed_events = execute_plan(&mut engine, &plan.edits_by_event, args.dry_run)?;
    let status = if args.dry_run {
        WriteStatus::DryRun {
            would_change: changed_events > 0,
        }
    } else {
        WriteStatus::committed(changed_events > 0)
    };
    let next_command =
        matches!(status, WriteStatus::Applied).then_some("clams report balance-sheet --detail");
    let action = match status {
        WriteStatus::DryRun { .. } => "dry run",
        WriteStatus::Applied => "applied",
        WriteStatus::Unchanged => "unchanged",
    };
    let mut message = format!(
        "Remapped `{}` -> `{}` ({action}): {} posting(s) across {} journal(s) and {} event(s) ({} event(s) changed)",
        plan.from_label,
        plan.to_label,
        plan.matched_postings,
        plan.matched_journals,
        matched_events,
        changed_events
    );
    for warning in &warnings {
        message.push_str("\nWarning: ");
        message.push_str(warning);
    }
    if let Some(next) = next_command {
        message.push_str("\nNext: ");
        message.push_str(next);
    }
    let value = status.with(json!({
        "schema": "clams.metadata-account-remap.v1",
        "from_account": {
            "id": plan.from_id.to_string(),
            "label": plan.from_label,
        },
        "to_account": {
            "id": plan.to_id.to_string(),
            "label": plan.to_label,
        },
        "matched_journals": plan.matched_journals,
        "matched_postings": plan.matched_postings,
        "matched_events": matched_events,
        "changed_events": changed_events,
        "warnings": warnings,
        "next_command": next_command,
    }));
    record_output(message, value)
}

fn collect_plan(
    engine: &Engine,
    args: &RemapAccountArgs,
    changed_at: Timestamp,
) -> CliResult<RemapPlan> {
    let read = engine.read()?;
    let from_record = read.account_by_selector(&args.from_account)?;
    let to_record = read.account_by_selector(&args.to_account)?;
    let from_id = from_record.definition.id;
    let to_id = to_record.definition.id;
    if from_id == to_id {
        return Err("--from-account and --to-account must name different accounts".into());
    }
    let mut query = crate::journals::selection_with_account(
        &args.criteria,
        Some(&args.from_account),
        engine,
        &read,
    )?;
    query.excluded = args.excluded.into();
    let limits = JournalReadLimits {
        max_journals: REMAP_PAGE_JOURNALS,
        ..JournalReadLimits::default()
    };
    let journals = read.journals(limits)?;
    let mut matched_journals: u64 = 0;
    let mut matched_postings: u64 = 0;
    let mut edits_by_event: BTreeMap<EventId, Vec<EventAnnotationEdit>> = BTreeMap::new();
    loop {
        let page = journals.page(&query)?;
        for event in &page.items {
            let effective = adjusted_journal(event)?;
            let mut event_matched = false;
            for posting in effective.postings() {
                if posting.account_id() == from_id {
                    event_matched = true;
                    matched_postings = matched_postings.saturating_add(1);
                    edits_by_event
                        .entry(event.metadata.event_id.clone())
                        .or_default()
                        .push(EventAnnotationEdit::SetAccount {
                            journal_id: event.journal.id().clone(),
                            line_id: posting.line_id().clone(),
                            account_id: to_id,
                            changed_at,
                        });
                }
            }
            if event_matched {
                matched_journals = matched_journals.saturating_add(1);
            }
        }
        let Some(next) = page.next else {
            break;
        };
        query.after = Some(next);
    }
    Ok(RemapPlan {
        from_id,
        from_label: from_record.definition.label,
        to_id,
        to_label: to_record.definition.label,
        matched_journals,
        matched_postings,
        edits_by_event,
    })
}

fn execute_plan(
    engine: &mut Engine,
    edits_by_event: &BTreeMap<EventId, Vec<EventAnnotationEdit>>,
    dry_run: bool,
) -> CliResult<u64> {
    let requests: Vec<EventAnnotationBatchRequest> = edits_by_event
        .iter()
        .map(|(event_id, edits)| EventAnnotationBatchRequest::new(event_id.clone(), edits.clone()))
        .collect();
    if dry_run {
        let plans = engine.read()?.plan_event_annotations_batch(&requests)?;
        Ok(u64::try_from(
            plans.iter().filter(|plan| plan.changed).count(),
        )?)
    } else {
        Ok(engine.edit_event_annotations_batch(&requests)?)
    }
}
