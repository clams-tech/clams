#![doc = "Automatic incremental journal processing after a successful connection sync."]

use clams_engine::{
    CancellationToken, Engine, ProcessJournalsRequest,
    connections::{ConnectionSyncRow, ConnectionSyncStatus},
};
use serde_json::{Value, json};

use crate::storage::Output;

#[doc = "Summary of automatic post-sync journal processing."]
pub(in crate::connection) struct AutoProcessSummary {
    pub processed: bool,
    pub already_fresh: bool,
    pub generation: Option<u64>,
    pub journals: Option<u64>,
    pub issues: Option<u64>,
    pub error: Option<String>,
}

#[doc = "Runs incremental journal processing when sync contacted a provider and `--no-process` was not passed."]
pub(super) fn maybe_process(
    engine: &mut Engine,
    rows: &[ConnectionSyncRow],
    no_process: bool,
    cancellation: &CancellationToken,
) -> Option<AutoProcessSummary> {
    if no_process || cancellation.is_cancelled() {
        return None;
    }
    let any_synced = rows.iter().any(|row| {
        matches!(
            row.status,
            ConnectionSyncStatus::Completed
                | ConnectionSyncStatus::AdvancedPartial
                | ConnectionSyncStatus::NeedsReview
                | ConnectionSyncStatus::Limited
        )
    });
    if !any_synced {
        return None;
    }
    if let Ok(read) = engine.read()
        && let Ok(fresh) = read.fresh_generation()
    {
        return Some(AutoProcessSummary {
            processed: false,
            already_fresh: true,
            generation: Some(fresh.generation.0),
            journals: Some(fresh.journal_count),
            issues: Some(fresh.issue_count),
            error: None,
        });
    }
    match engine.process_journals(&ProcessJournalsRequest::new(false), cancellation, None) {
        Ok(receipt) => Some(AutoProcessSummary {
            processed: true,
            already_fresh: false,
            generation: Some(receipt.published.generation.0),
            journals: Some(receipt.published.journal_count),
            issues: Some(receipt.published.issue_count),
            error: None,
        }),
        Err(error) => Some(AutoProcessSummary {
            processed: false,
            already_fresh: false,
            generation: None,
            journals: None,
            issues: None,
            error: Some(error.to_string()),
        }),
    }
}

#[doc = "Attaches automatic journal processing results to a `clams.connection-sync.v1` output."]
pub(in crate::connection) fn apply_to_output(output: &mut Output, summary: &AutoProcessSummary) {
    let journals_json = json!({
        "processed": summary.processed,
        "already_fresh": summary.already_fresh,
        "generation": summary.generation,
        "journal_count": summary.journals,
        "issue_count": summary.issues,
        "error": summary.error,
    });
    let next_override = if summary.error.is_none() {
        if summary.issues.unwrap_or(0) > 0 {
            Some("clams journals issues list")
        } else {
            Some("clams report balance-sheet")
        }
    } else {
        None
    };
    if let Some(obj) = output.value.as_object_mut() {
        obj.insert("journals".to_owned(), journals_json);
        if let Some(new_next) = next_override
            && obj.get("next_command").and_then(Value::as_str) == Some("clams journals process")
        {
            obj.insert("next_command".to_owned(), json!(new_next));
        }
    }
    if crate::presentation::plain() {
        output.message = crate::presentation::plain_record(&output.value);
        return;
    }
    let summary_line = if let Some(error) = summary.error.as_deref() {
        Some(format!(
            "Journals: automatic processing failed ({error}); run `clams journals process`."
        ))
    } else if summary.processed {
        Some(format!(
            "Journals: processed generation {} ({} journal(s), {} issue(s))",
            summary.generation.unwrap_or(0),
            summary.journals.unwrap_or(0),
            summary.issues.unwrap_or(0),
        ))
    } else if summary.already_fresh {
        Some(format!(
            "Journals: already fresh (generation {})",
            summary.generation.unwrap_or(0)
        ))
    } else {
        None
    };
    if let Some(line) = summary_line {
        if let Some(new_next) = next_override
            && output
                .message
                .contains(crate::connection::sync_control::JOURNALS_NEXT)
        {
            let replacement = format!("{line}\nNext: {new_next}");
            output.message = output
                .message
                .replace(crate::connection::sync_control::JOURNALS_NEXT, &replacement);
        } else {
            output.message = format!("{}\n{line}", output.message);
        }
    }
}
