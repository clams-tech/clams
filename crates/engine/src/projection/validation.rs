#![doc = "Effective report coverage derived from artifact and input coverage."]

use super::{
    ArtifactCoverage, InputCoverage, JournalCsvEvidenceSummary, PublishedGeneration, ReportCoverage,
};

pub(crate) fn effective_artifact_report_coverage(
    generation: &PublishedGeneration,
    requested: &ReportCoverage,
    evidence: JournalCsvEvidenceSummary,
) -> ReportCoverage {
    let artifact_input = if generation.issue_count != 0 {
        InputCoverage::Partial
    } else {
        match generation.coverage {
            ArtifactCoverage::Complete => InputCoverage::Complete,
            ArtifactCoverage::Partial => InputCoverage::Partial,
            ArtifactCoverage::Unknown => InputCoverage::Unknown,
        }
    };
    effective_report_coverage(requested, artifact_input, evidence)
}

fn effective_report_coverage(
    requested: &ReportCoverage,
    artifact_input: InputCoverage,
    evidence: JournalCsvEvidenceSummary,
) -> ReportCoverage {
    let artifact_input = if evidence.requires_incomplete_status() {
        InputCoverage::Partial
    } else {
        artifact_input
    };
    let input = combine_input_coverage(requested.input(), artifact_input);
    match requested.summary() {
        Some(summary) => ReportCoverage::from_summary(input, summary.clone()),
        None => ReportCoverage::new(input, requested.issues().to_vec()),
    }
}

const fn combine_input_coverage(left: InputCoverage, right: InputCoverage) -> InputCoverage {
    if matches!(left, InputCoverage::Partial) || matches!(right, InputCoverage::Partial) {
        InputCoverage::Partial
    } else if matches!(left, InputCoverage::Unknown) || matches!(right, InputCoverage::Unknown) {
        InputCoverage::Unknown
    } else {
        InputCoverage::Complete
    }
}

