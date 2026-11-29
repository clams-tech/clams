#![doc = "Readable summaries and formatting of typed accounting issue reasons."]

use clams_engine::issue_detail::{BitcoinOutcome, IssueDetail, OutcomeReason, ReasonCode};

pub(super) fn format_reason(reason: &OutcomeReason) -> String {
    match reason {
        OutcomeReason::Code(code) => code_text(code),
        OutcomeReason::Message { message } => message.clone(),
        OutcomeReason::Facts { facts } => facts_text(facts),
    }
}

fn code_text(reason: &ReasonCode) -> String {
    let mut text = reason.code.clone();
    if !reason.facts.is_empty() {
        text = format!("{text} ({})", facts_text(&reason.facts));
    }
    match &reason.detail {
        Some(detail) => format!("{text}: {}", format_reason(detail)),
        None => text,
    }
}

fn facts_text(facts: &std::collections::BTreeMap<String, String>) -> String {
    facts
        .iter()
        .map(|(name, value)| format!("{name}: {value}"))
        .collect::<Vec<_>>()
        .join(", ")
}

pub(in crate::journals::issues) fn summary(detail: &IssueDetail, source: Option<&str>) -> String {
    match detail {
        IssueDetail::StatementReview(review) => {
            clams_engine::issue_detail::statement_review_reason(source, &review.reason)
        }
        IssueDetail::Liquid(review) => review.detail.clone(),
        IssueDetail::ArchivedLightning(review) => review.outcome.detail.clone(),
        IssueDetail::NodeWallet(review) => {
            format!("Node wallet requires review: {}", review.code)
        }
        IssueDetail::Bitcoin(outcome) => bitcoin(outcome),
        IssueDetail::ManagedBalance(review) => format!(
            "Activity {}: {}",
            review.provider_id,
            review.reasons.join("; ")
        ),
        IssueDetail::MetadataReview(review) => review.reason.clone(),
    }
}

fn bitcoin(outcome: &BitcoinOutcome) -> String {
    outcome.reasons.first().map_or_else(
        || {
            format!(
                "Reason unavailable for Bitcoin {} outcome ({})",
                outcome.kind, outcome.disposition
            )
        },
        format_reason,
    )
}
