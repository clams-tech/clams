#![doc = r" CSV records and evidence summary of a journal entries export."]

use serde::Serialize;

use crate::{ReportCoverage, ReportIssue, ReportIssueKind};

use super::{CsvError, JournalCsvProvenance};

#[doc = r" Declared and retained application evidence counts recorded in the CSV report record."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct JournalCsvEvidenceSummary {
    declared_issue_count: u64,
    retained_issue_count: u64,
    evidence_complete: bool,
}

impl JournalCsvEvidenceSummary {
    #[doc = r" Describes durable evidence declared by a report artifact and actually retained by a caller."]
    #[must_use]
    pub const fn new(declared_issue_count: u64, retained_issue_count: u64) -> Self {
        Self {
            declared_issue_count,
            retained_issue_count,
            evidence_complete: declared_issue_count == retained_issue_count,
        }
    }

    #[doc = r" Describes a report with no separate application evidence records."]
    #[must_use]
    pub const fn empty() -> Self {
        Self::new(0, 0)
    }

    #[doc = r" Number of retained issue records promised by this summary."]
    #[must_use]
    pub const fn retained_issue_count(self) -> u64 {
        self.retained_issue_count
    }

    #[doc = r" Whether the retained count equals the declared count."]
    #[must_use]
    pub const fn evidence_complete(self) -> bool {
        self.evidence_complete
    }

    #[doc = r" Whether declared, retained, or missing application evidence makes the report incomplete."]
    #[must_use]
    pub const fn requires_incomplete_status(self) -> bool {
        self.declared_issue_count != 0 || self.retained_issue_count != 0 || !self.evidence_complete
    }
}

#[derive(Serialize)]
struct ReportRecord<'a> {
    schema: &'static str,
    caller_issues: Vec<CallerIssue<'a>>,
    caller_issue_summary: Option<CallerIssueSummary<'a>>,
    application_evidence: JournalCsvEvidenceSummary,
    #[serde(skip_serializing_if = "Option::is_none")]
    provenance: Option<&'a super::JournalCsvProvenance>,
}

#[derive(Serialize)]
struct CallerIssue<'a> {
    source: &'a str,
    kind: &'static str,
    detail: &'a str,
}

#[derive(Serialize)]
struct CallerIssueSummary<'a> {
    skipped: u64,
    needs_review: u64,
    failed: u64,
    audit_reference: &'a str,
}

#[derive(Serialize)]
struct RetainedIssue<'a> {
    id: &'a str,
    kind: &'a str,
    bytes: &'a [u8],
}

pub(super) fn report_json(
    coverage: &ReportCoverage,
    evidence: JournalCsvEvidenceSummary,
    provenance: Option<&JournalCsvProvenance>,
) -> Result<String, CsvError> {
    let caller_issues = coverage.issues().iter().map(caller_issue).collect();
    let caller_issue_summary = coverage.summary().map(|summary| CallerIssueSummary {
        skipped: summary.skipped(),
        needs_review: summary.needs_review(),
        failed: summary.failed(),
        audit_reference: summary.audit_reference(),
    });
    encode(&ReportRecord {
        schema: "clams.journal-entries.v1",
        caller_issues,
        caller_issue_summary,
        application_evidence: evidence,
        provenance,
    })
}

pub(super) fn retained_issue_json(id: &str, kind: &str, bytes: &[u8]) -> Result<String, CsvError> {
    encode(&RetainedIssue { id, kind, bytes })
}

fn caller_issue(issue: &ReportIssue) -> CallerIssue<'_> {
    CallerIssue {
        source: issue.source(),
        kind: match issue.kind() {
            ReportIssueKind::NeedsReview => "needs_review",
            ReportIssueKind::Failed => "failed",
            ReportIssueKind::Skipped => "skipped",
        },
        detail: issue.detail(),
    }
}

fn encode(value: &impl Serialize) -> Result<String, CsvError> {
    serde_json::to_string(value).map_err(CsvError::EvidenceEncode)
}
