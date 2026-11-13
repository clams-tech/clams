#![doc = "Retained issue evidence for CSV journal export."]

use clams_reports::journal_entries::JournalCsvEvidenceSummary;
use clams_storage_sqlite::api::{JournalIssue, PageLimit};

use super::{CancellationToken, ProjectionError};
use crate::EngineRead;

pub(crate) struct CsvEvidence {
    pub issues: Vec<JournalIssue>,
    pub summary: JournalCsvEvidenceSummary,
}

pub(crate) fn load(
    read: &EngineRead<'_>,
    declared_issues: u64,
    cancellation: &CancellationToken,
) -> Result<CsvEvidence, ProjectionError> {
    let mut issues = Vec::new();
    let mut cursor = None;
    loop {
        check_cancelled(cancellation)?;
        let page = read
            .journal_issues(cursor.as_ref(), PageLimit::default())
            .map_err(ProjectionError::SourceStorage)?;
        issues.extend(page.items);
        cursor = page.next;
        if cursor.is_none() {
            break;
        }
    }
    let retained_issues = u64::try_from(issues.len()).map_err(ProjectionError::invalid_because(
        "retained CSV issue count exceeds u64",
    ))?;
    Ok(CsvEvidence {
        issues,
        summary: JournalCsvEvidenceSummary::new(declared_issues, retained_issues),
    })
}

fn check_cancelled(cancellation: &CancellationToken) -> Result<(), ProjectionError> {
    if cancellation.is_cancelled() {
        Err(ProjectionError::Cancelled { artifact: None })
    } else {
        Ok(())
    }
}
