#![doc = r" Root generation coverage aggregated from per-source outcomes."]

use super::{JournalSourceCoverage, JournalSourceOutcome, JournalSourceStatus};
use clams_journal::artifact::ArtifactCoverage;

#[doc = r" Returns `Complete` only when at least one source proves complete history and every journaled"]
#[doc = r" source proves complete history for its scope with no issues. A journaled source that retained no"]
#[doc = r" records and claims no coverage, such as an empty statement scope, contributes no history and is"]
#[doc = r" ignored; a book with no complete source stays `Partial`. A source"]
#[doc = r" with partial coverage, even an empty one, or one that is not synced, needs evidence, or needs"]
#[doc = r" review keeps the root `Partial`, as does any journal or issue no source owns."]
pub(super) fn root(sources: &[JournalSourceOutcome]) -> ArtifactCoverage {
    let evidenced = sources
        .iter()
        .any(|source| matches!(source.coverage, JournalSourceCoverage::Complete));
    if evidenced && sources.iter().all(supports_complete) {
        ArtifactCoverage::Complete
    } else {
        ArtifactCoverage::Partial
    }
}

const fn supports_complete(source: &JournalSourceOutcome) -> bool {
    match source.status {
        JournalSourceStatus::Journaled => match source.coverage {
            JournalSourceCoverage::Complete => source.issue_count == 0,
            JournalSourceCoverage::None => source.record_count == 0 && source.issue_count == 0,
            JournalSourceCoverage::Partial => false,
        },
        JournalSourceStatus::NeedsReview
        | JournalSourceStatus::NeedsEvidence
        | JournalSourceStatus::NotSynced => false,
    }
}
