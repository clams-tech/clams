#![doc = r" Retained reasons of Bitcoin outcomes that did not post, taken from the domain's typed reasons."]

use super::ProjectionError;
use crate::projection::issue_detail::SpendIssue;
use clams_core::{
    bitcoin::processing::{
        BitcoinGroupDisposition, BitcoinGroupOutcome, BitcoinSpendCheck, BitcoinSpendIssue,
    },
    transaction::TransactionDisposition,
};
use serde::Serialize;
use serde_json::Value;

pub(super) fn reason(value: &impl Serialize) -> Result<Value, ProjectionError> {
    Ok(serde_json::to_value(value)?)
}

fn spend_issue(issue: &BitcoinSpendIssue) -> SpendIssue {
    match issue {
        BitcoinSpendIssue::MissingInputSet { previous_output } => SpendIssue::MissingInputSet {
            previous_output: previous_output.to_string(),
        },
        BitcoinSpendIssue::UnknownCompleteness { previous_output } => {
            SpendIssue::UnknownCompleteness {
                previous_output: previous_output.to_string(),
            }
        }
        BitcoinSpendIssue::MissingCurrentTransaction {
            previous_output,
            txid,
        } => SpendIssue::MissingCurrentTransaction {
            previous_output: previous_output.to_string(),
            txid: txid.to_string(),
        },
        BitcoinSpendIssue::ConflictingSpends {
            previous_output,
            candidates,
        } => SpendIssue::ConflictingSpends {
            previous_output: previous_output.to_string(),
            candidates: candidates
                .iter()
                .map(|candidate| candidate.txid().to_string())
                .collect(),
        },
    }
}

fn group_reason(group: &BitcoinGroupOutcome) -> Result<(Value, Vec<SpendIssue>), ProjectionError> {
    let spend_issues = if let Some(Ok(BitcoinSpendCheck::NeedsReview(issues))) = group.spend_check()
    {
        issues.iter().map(spend_issue).collect()
    } else {
        Vec::new()
    };
    let reason = match group.disposition() {
        BitcoinGroupDisposition::Posted(_) => Value::Null,
        BitcoinGroupDisposition::Skipped(skip) => reason(skip)?,
        BitcoinGroupDisposition::NeedsReview(review) => reason(review)?,
        BitcoinGroupDisposition::Failed(failure) => Value::String(failure.to_string()),
    };
    Ok((reason, spend_issues))
}

#[doc = r" The reason an ordinary transaction did not post and the input spends that hold it for review."]
pub(super) fn transaction(
    outcome: &TransactionDisposition,
) -> Result<(Value, Vec<SpendIssue>), ProjectionError> {
    match outcome {
        TransactionDisposition::Ordinary(group) => group_reason(group),
        TransactionDisposition::NeedsReview(reviews) => Ok((
            reason(
                &reviews
                    .iter()
                    .map(super::review::routing_review)
                    .collect::<Vec<_>>(),
            )?,
            Vec::new(),
        )),
    }
}
