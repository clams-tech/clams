#![doc = r" Root generation coverage aggregated from per-source outcomes."]

use super::{JournalSourceCoverage, JournalSourceOutcome, JournalSourceStatus};
use clams_journal::artifact::ArtifactCoverage;

#[doc = r" Returns `Complete` only when at least one source proves complete history and every journaled"]
#[doc = r" source proves complete history for its scope with no issues. A journaled source that retained no"]
#[doc = r" records and claims no coverage, such as an empty statement scope, contributes no history and is"]
#[doc = r" ignored; a book with no evidenced or imported source stays `Partial`. A source with partial"]
#[doc = r" coverage, issues, or status `NotSynced`, `NeedsEvidence`, or `NeedsReview` keeps the root"]
#[doc = r" `Partial`, as does any journal or issue no source owns. Otherwise, when at least one journaled"]
#[doc = r" source has `Unknown` coverage (such as offline imports), the root is `Unknown`."]
pub(super) fn root(sources: &[JournalSourceOutcome]) -> ArtifactCoverage {
    let mut has_complete = false;
    let mut has_unknown = false;
    for source in sources {
        match contribution(source) {
            Contribution::Empty => {}
            Contribution::Complete => has_complete = true,
            Contribution::Unknown => has_unknown = true,
            Contribution::Partial => return ArtifactCoverage::Partial,
        }
    }
    if has_unknown {
        ArtifactCoverage::Unknown
    } else if has_complete {
        ArtifactCoverage::Complete
    } else {
        ArtifactCoverage::Partial
    }
}

enum Contribution {
    Empty,
    Complete,
    Unknown,
    Partial,
}

const fn contribution(source: &JournalSourceOutcome) -> Contribution {
    match source.status {
        JournalSourceStatus::Journaled => match source.coverage {
            JournalSourceCoverage::Complete if source.issue_count == 0 => Contribution::Complete,
            JournalSourceCoverage::Unknown if source.issue_count == 0 => Contribution::Unknown,
            JournalSourceCoverage::None if source.record_count == 0 && source.issue_count == 0 => {
                Contribution::Empty
            }
            JournalSourceCoverage::Complete
            | JournalSourceCoverage::Unknown
            | JournalSourceCoverage::None
            | JournalSourceCoverage::Partial => Contribution::Partial,
        },
        JournalSourceStatus::NeedsReview
        | JournalSourceStatus::NeedsEvidence
        | JournalSourceStatus::NotSynced => Contribution::Partial,
    }
}

