#![doc = r" Presentation of Bitcoin and Liquid issues."]

use clams_engine::issue_detail::{BitcoinOutcome, LiquidReview, SpendIssue, journal_origin};
use clams_journal::JournalOrigin;
use serde_json::{Value, json};

use super::presented::{Presented, optional};
use super::reason::format_reason;
use crate::storage::CliResult;

pub(super) fn present(outcome: &BitcoinOutcome) -> CliResult<Presented> {
    let origin = outcome.origin.as_deref().map(journal_origin).transpose()?;
    let presented = Presented::tagged("bitcoin_outcome", outcome)?
        .json_field("origin", origin_json(origin.as_ref()))
        .field("Decision", &outcome.kind)
        .field("Disposition", &outcome.disposition)
        .field("Transaction", optional(outcome.txid.as_ref()))
        .field("Origin", optional(origin.as_ref().map(origin_text)))
        .list("Journals", outcome.journal_ids.iter().cloned());
    let presented = match outcome.reasons.as_slice() {
        [reason] => presented.field("Reason", format_reason(reason)),
        reasons => presented.list("Reasons", reasons.iter().map(format_reason)),
    };
    Ok(presented.list("Spend issues", outcome.spend_issues.iter().map(spend_issue)))
}

fn spend_issue(issue: &SpendIssue) -> String {
    match issue {
        SpendIssue::MissingInputSet { previous_output } => {
            format!("missing_input_set (previous_output: {previous_output})")
        }
        SpendIssue::UnknownCompleteness { previous_output } => {
            format!("unknown_completeness (previous_output: {previous_output})")
        }
        SpendIssue::MissingCurrentTransaction {
            previous_output,
            txid,
        } => format!(
            "missing_current_transaction (previous_output: {previous_output}, txid: {txid})"
        ),
        SpendIssue::ConflictingSpends {
            previous_output,
            candidates,
        } => format!(
            "conflicting_spends (previous_output: {previous_output}, candidates: {})",
            candidates.join(", ")
        ),
    }
}

fn origin_json(origin: Option<&JournalOrigin>) -> Value {
    origin.map_or(
        Value::Null,
        |origin| json!({"entity": origin.canonical_entity_id(), "kind": origin.canonical_kind()}),
    )
}

fn origin_text(origin: &JournalOrigin) -> String {
    format!(
        "{} ({})",
        origin.canonical_entity_id(),
        origin.canonical_kind()
    )
}

pub(super) fn liquid(review: &LiquidReview) -> CliResult<Presented> {
    Ok(Presented::tagged("liquid_review", review)?.field("Transaction", &review.txid))
}
