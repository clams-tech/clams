#![doc = "Loads the journal evidence and coverage a balance sheet read depends on."]

use clams_journal::artifact::ArtifactCoverage;
use clams_ledger::balances::JournalCoverage;
use clams_storage_sqlite::api::{JournalIssue, PageLimit, PublishedGeneration};

use crate::JournalReadError;
use crate::{CancellationToken, EngineRead, ProjectionError};

pub(crate) struct Evidence {
    pub issues: Vec<JournalIssue>,
    pub complete: bool,
    pub coverage: JournalCoverage,
}

pub(crate) fn load(
    read: &EngineRead<'_>,
    generation: &PublishedGeneration,
    cancellation: &CancellationToken,
) -> Result<Evidence, JournalReadError> {
    let mut issues = Vec::new();
    let mut cursor = None;
    loop {
        if cancellation.is_cancelled() {
            return Err(ProjectionError::Cancelled { artifact: None }.into());
        }
        let page = read.journal_issues(cursor.as_ref(), PageLimit::default())?;
        issues.extend(page.items);
        cursor = page.next;
        if cursor.is_none() {
            break;
        }
    }
    let complete = count(issues.len())? == generation.issue_count;
    let coverage = coverage(generation, &issues);
    Ok(Evidence {
        issues,
        complete,
        coverage,
    })
}

fn count(len: usize) -> Result<u64, JournalReadError> {
    u64::try_from(len)
        .map_err(ProjectionError::invalid_because(
            "balance sheet evidence count exceeds u64",
        ))
        .map_err(JournalReadError::from)
}

fn coverage(generation: &PublishedGeneration, issues: &[JournalIssue]) -> JournalCoverage {
    if generation.issue_count != 0 || !issues.is_empty() {
        return JournalCoverage::Partial;
    }
    match generation.coverage {
        ArtifactCoverage::Complete => JournalCoverage::Complete,
        ArtifactCoverage::Partial => JournalCoverage::Partial,
        ArtifactCoverage::Unknown => JournalCoverage::Unknown,
    }
}
