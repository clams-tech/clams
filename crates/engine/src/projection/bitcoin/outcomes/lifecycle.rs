#![doc = r" Shared settlement of prepared lifecycle applications into stored group outcomes."]

use super::{ProjectionError, materialize::GroupOutcome};
use clams_journal::JournalEnvelope;
use serde_json::Value;
use std::fmt::Display;

#[doc = r" A prepared lifecycle application, classified without its domain-specific enum."]
pub(super) enum Settled<Prepared> {
    Prepared(Prepared),
    Skipped(Value),
    NeedsReview(Value),
    Failed(Value),
}

pub(super) const fn outcome(
    kind: &'static str,
    disposition: &'static str,
    reason: Value,
    review: bool,
) -> GroupOutcome {
    (kind, disposition, Vec::new(), Vec::new(), reason, review)
}

fn posted(kind: &'static str, journals: Vec<JournalEnvelope>) -> GroupOutcome {
    let ids = journals
        .iter()
        .map(|journal| journal.id().as_str().to_owned())
        .collect();
    (kind, "posted", ids, journals, Value::Null, false)
}

#[doc = r" The prepared application, or the failed outcome when it could not be prepared."]
pub(super) fn begin<Prepared>(
    kind: &'static str,
    result: Result<Prepared, String>,
) -> Result<Prepared, GroupOutcome> {
    result.map_err(|error| outcome(kind, "failed", Value::String(error), true))
}

#[doc = r" Journalizes a prepared application and runs `on_posted` only after journalization succeeded."]
pub(super) fn settle<Prepared, JournalizeError: Display>(
    kind: &'static str,
    settled: Settled<Prepared>,
    journalize: impl FnOnce(
        &Prepared,
    )
        -> Result<Result<Vec<JournalEnvelope>, JournalizeError>, ProjectionError>,
    on_posted: impl FnOnce(&Prepared) -> Result<(), ProjectionError>,
) -> Result<GroupOutcome, ProjectionError> {
    Ok(match settled {
        Settled::Prepared(prepared) => match journalize(&prepared)? {
            Ok(journals) => {
                on_posted(&prepared)?;
                posted(kind, journals)
            }
            Err(error) => outcome(kind, "failed", Value::String(error.to_string()), true),
        },
        Settled::Skipped(detail) => outcome(kind, "skipped", detail, false),
        Settled::NeedsReview(detail) => outcome(kind, "needs_review", detail, true),
        Settled::Failed(detail) => outcome(kind, "failed", detail, true),
    })
}
