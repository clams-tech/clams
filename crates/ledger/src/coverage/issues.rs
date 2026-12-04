#![doc = r" Report issues and their summary."]

use super::{CoverageError, validate_text};

#[doc = r" An explicit non-posted outcome retained alongside report rows."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportIssueKind {
    #[doc = r" Facts require review before their accounting can be established."]
    NeedsReview,
    #[doc = r" An import, interpretation, or account-mapping operation failed."]
    Failed,
    #[doc = r" The caller established that this source needs no additional posting."]
    #[doc = r""]
    #[doc = r" Examples include an exact duplicate already represented by a journal,"]
    #[doc = r" or an unsuccessful payment attempt with no settled balance movement."]
    #[doc = r" Unsupported or unexamined activity belongs in `NeedsReview` or `Failed`."]
    Skipped,
}

impl ReportIssueKind {
    #[doc = r" Returns the stable lowercase label for this issue kind."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NeedsReview => "needs_review",
            Self::Failed => "failed",
            Self::Skipped => "skipped",
        }
    }
}

#[doc = r" A source reference and explanation for an activity that did not produce a row."]
#[doc = r""]
#[doc = r" References are source-native strings: some failures happen before a valid"]
#[doc = r" journal ID exists. These values are audit context, not accounting identity."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportIssue {
    pub(super) source: String,
    pub(super) kind: ReportIssueKind,
    pub(super) detail: String,
}

#[doc = r" Aggregate non-posted outcome counts backed by a durable audit reference."]
#[doc = r""]
#[doc = r" This bounded summary deliberately carries no individual issue details. The"]
#[doc = r" caller must persist every underlying outcome before using the reference in a"]
#[doc = r" report. The reference identifies that complete external audit record; it is"]
#[doc = r" not a sample and must not contain raw error text or secrets."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportIssueSummary {
    pub(super) skipped: u64,
    pub(super) needs_review: u64,
    pub(super) failed: u64,
    pub(super) audit_reference: String,
}

impl ReportIssueSummary {
    #[doc = r" Validates an aggregate summary and its bounded audit reference."]
    #[doc = r""]
    #[doc = r" The reference follows the same nonempty, trimmed, control-free, and"]
    #[doc = r" [`super::MAX_ISSUE_TEXT_BYTES`] UTF-8 byte contract as detailed issue text."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`CoverageError`] when `audit_reference` violates its text"]
    #[doc = r" contract."]
    pub fn try_new(
        skipped: u64,
        needs_review: u64,
        failed: u64,
        audit_reference: &str,
    ) -> Result<Self, CoverageError> {
        validate_text(audit_reference, "audit_reference")?;
        Ok(Self {
            skipped,
            needs_review,
            failed,
            audit_reference: audit_reference.to_owned(),
        })
    }

    #[doc = r" Returns the number of activities conclusively requiring no journal."]
    #[must_use]
    pub const fn skipped(&self) -> u64 {
        self.skipped
    }

    #[doc = r" Returns the number of activities requiring accounting review."]
    #[must_use]
    pub const fn needs_review(&self) -> u64 {
        self.needs_review
    }

    #[doc = r" Returns the number of activities that failed processing."]
    #[must_use]
    pub const fn failed(&self) -> u64 {
        self.failed
    }

    #[doc = r" Returns the durable reference for the complete detailed audit record."]
    #[must_use]
    pub fn audit_reference(&self) -> &str {
        &self.audit_reference
    }
}

impl ReportIssue {
    #[doc = r" Validates nonempty, trimmed, control-free source and explanation text."]
    #[doc = r""]
    #[doc = r" Each field permits Unicode and at most [`super::MAX_ISSUE_TEXT_BYTES`] UTF-8"]
    #[doc = r" bytes. Callers should supply concise, non-secret descriptions."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`CoverageError`] if either field violates its text contract."]
    pub fn try_new(
        source: &str,
        kind: ReportIssueKind,
        detail: &str,
    ) -> Result<Self, CoverageError> {
        validate_text(source, "source")?;
        validate_text(detail, "detail")?;
        Ok(Self {
            source: source.to_owned(),
            kind,
            detail: detail.to_owned(),
        })
    }

    #[doc = r" Returns the original source reference."]
    #[must_use]
    pub fn source(&self) -> &str {
        &self.source
    }

    #[doc = r" Returns the disposition of this source activity."]
    #[must_use]
    pub const fn kind(&self) -> ReportIssueKind {
        self.kind
    }

    #[doc = r" Returns the caller's explanation."]
    #[must_use]
    pub fn detail(&self) -> &str {
        &self.detail
    }
}
