#![doc = r" Shared statement import output and corrections."]

use crate::storage::{CliResult, Output, record_output};
use clams_engine::{StatementEventCorrection, StatementEventDisposition, StatementImportReceipt};
use clams_journal::statement::{MAX_STATEMENT_EVENT_ID_BYTES, MAX_STATEMENT_ORIGINAL_BYTES};
use clams_ledger::Revision;
use serde_json::json;
use std::fmt::Write as _;

const fn disposition_label(disposition: StatementEventDisposition) -> &'static str {
    match disposition {
        StatementEventDisposition::Endpoint => "endpoint",
        StatementEventDisposition::Trade => "trade",
        StatementEventDisposition::Movement => "movement",
        StatementEventDisposition::Review => "review",
        StatementEventDisposition::Unavailable => "unavailable",
    }
}

pub(super) fn import_output(
    family: &str,
    source: &str,
    imported_at_millis: i64,
    receipt: &StatementImportReceipt,
) -> CliResult<Output> {
    let mut message = if receipt.imported {
        format!(
            "Imported {} {family} events with {} review rows; history coverage is complete",
            receipt.event_ids.len(),
            receipt.review_rows
        )
    } else {
        format!("This {family} file was already imported; nothing changed")
    };
    for outcome in &receipt.outcomes {
        write!(
            message,
            "\nCorrection authority: {}={}; target {}; outcome {} revision {} {}; review at import {}",
            outcome.requested_event_id,
            outcome.current_target_revision.0,
            disposition_label(outcome.current_target_disposition),
            outcome.outcome_event_id,
            outcome.current_outcome_revision.0,
            disposition_label(outcome.current_outcome_disposition),
            outcome.outcome_review_at_application,
        )?;
    }
    record_output(
        message,
        json!({
            "schema": "clams.connection-import.v1",
            "source": source,
            "history_coverage": "complete",
            "archive_id": receipt.archive_id,
            "imported": receipt.imported,
            "revision": receipt.revision,
            "imported_at_millis": imported_at_millis,
            "event_ids": receipt.event_ids,
            "review_rows": receipt.review_rows,
            "outcomes": receipt.outcomes,
        }),
    )
}

pub(super) fn correction(value: &str) -> CliResult<StatementEventCorrection> {
    let (event_id, revision) = value
        .rsplit_once('=')
        .ok_or("--correction must use EVENT_ID=REVISION")?;
    if event_id.is_empty() || event_id.len() > MAX_STATEMENT_EVENT_ID_BYTES {
        return Err("--correction event ID is empty or exceeds the supported bound".into());
    }
    let revision = revision.parse::<u64>()?;
    if revision == 0 {
        return Err("--correction revision must be greater than zero".into());
    }
    Ok(StatementEventCorrection {
        event_id: event_id.to_owned(),
        expected_revision: Revision(revision),
    })
}

pub(super) fn read_bounded(path: &std::path::Path) -> CliResult<Vec<u8>> {
    let maximum = u64::try_from(MAX_STATEMENT_ORIGINAL_BYTES)?;
    let original = crate::presentation::read_up_to(path, maximum.saturating_add(1))?;
    if original.len() > MAX_STATEMENT_ORIGINAL_BYTES {
        return Err(format!(
            "Statement CSV exceeds the {MAX_STATEMENT_ORIGINAL_BYTES}-byte input limit"
        )
        .into());
    }
    Ok(original)
}
