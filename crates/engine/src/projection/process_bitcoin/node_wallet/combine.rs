#![doc = r" One outcome from what several owned nodes report about the same transaction: each node's own legs, joined into the transaction's journals."]

use clams_journal::JournalEnvelope;
use clams_ledger::JournalGroup;

use crate::ProjectionError;

use super::NodeWalletOutcome;
use super::common::review_outcome;

#[doc = r" Joins the outcomes the owned nodes report for one transaction, in source order."]
#[doc = r" Journals of the same identity become one journal holding every node's legs, at the"]
#[doc = r" earliest node time. A node in review keeps its issue while the other nodes' journals"]
#[doc = r" post; a node with nothing to book adds only its issues."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Fails when a joined journal cannot be represented."]
pub(super) fn combine(
    mut outcomes: Vec<NodeWalletOutcome>,
) -> Result<Option<NodeWalletOutcome>, ProjectionError> {
    if outcomes.len() <= 1 {
        return Ok(outcomes.pop());
    }
    let kind = outcomes
        .iter()
        .find(|outcome| outcome.disposition != "skipped")
        .or_else(|| outcomes.first())
        .map_or("ordinary", |outcome| outcome.kind);
    let review = outcomes.iter().any(|outcome| outcome.review);
    let mut related_details = Vec::new();
    let mut journals = Vec::new();
    for outcome in outcomes {
        related_details.extend(outcome.related_details);
        journals.extend(outcome.journals);
    }
    let journals = match join(journals) {
        Ok(journals) => journals,
        Err(reason) => {
            return review_outcome(
                kind,
                "conflicting_node_legs",
                serde_json::json!({"reason": reason}),
            )
            .map(Some);
        }
    };
    let disposition = if review {
        "needs_review"
    } else if journals.is_empty() {
        "skipped"
    } else {
        "posted"
    };
    Ok(Some(NodeWalletOutcome {
        kind,
        disposition,
        journal_ids: if disposition == "posted" {
            journals
                .iter()
                .map(|journal| journal.id().as_str().to_owned())
                .collect()
        } else {
            Vec::new()
        },
        journals,
        review,
        related_details,
    }))
}

#[doc = r" Joins journals sharing an identity into one, keeping the first one's kind and origin."]
fn join(journals: Vec<JournalEnvelope>) -> Result<Vec<JournalEnvelope>, String> {
    let mut joined: Vec<JournalEnvelope> = Vec::with_capacity(journals.len());
    for journal in journals {
        let Some(index) = joined
            .iter()
            .position(|existing| existing.id() == journal.id())
        else {
            joined.push(journal);
            continue;
        };
        let existing = joined.remove(index);
        let timestamp = existing.timestamp().min(journal.timestamp());
        let (kind, origin) = (existing.kind().clone(), existing.origin().clone());
        let mut details = existing.details().clone();
        details.merge_missing(journal.details());
        let id = existing.id().clone();
        let mut postings = existing.into_journal().postings().to_vec();
        postings.extend_from_slice(journal.postings());
        let group = JournalGroup::try_new(id, timestamp, postings)
            .map_err(|error| format!("node legs do not join into one journal: {error}"))?;
        joined.insert(
            index,
            JournalEnvelope::new(group, kind, origin).with_details(details),
        );
    }
    Ok(joined)
}
