#![doc = r" Caller-supplied source coverage and explicit non-posted outcomes."]

use std::fmt;

use thiserror::Error;

#[doc = r" Maximum UTF-8 bytes in an issue source reference or explanation."]
pub const MAX_ISSUE_TEXT_BYTES: usize = 4_096;

#[doc = r" Whether the caller has accounted for all source input for the requested report."]
#[doc = r""]
#[doc = r" This describes the entire requested source set and time range, including"]
#[doc = r" failed imports and wallets that produced no journals. A successful import"]
#[doc = r" page, balanced journals, or an empty result does not establish completeness."]
#[doc = r" The reporting library cannot independently verify this external assertion."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputCoverage {
    #[doc = r" The caller asserts that every requested source and interval was covered."]
    Complete,
    #[doc = r" The caller knows that some requested source input is missing."]
    Partial,
    #[doc = r" The caller has not established whether all requested input was covered."]
    Unknown,
}

impl InputCoverage {
    #[doc = r" Returns the stable lowercase label for this input coverage."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Complete => "complete",
            Self::Partial => "partial",
            Self::Unknown => "unknown",
        }
    }
}

#[doc = r" Whether a report can be exported as a complete set of journal entries."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportStatus {
    #[doc = r" Input coverage is complete and every activity has a resolved disposition."]
    Complete,
    #[doc = r" Known missing input or unresolved activity prevents a complete report."]
    Incomplete,
    #[doc = r" Input coverage has not been established, with no known unresolved issues."]
    Unknown,
}

impl ReportStatus {
    #[doc = r" Returns the stable lowercase name of the report status."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Complete => "complete",
            Self::Incomplete => "incomplete",
            Self::Unknown => "unknown",
        }
    }
}

impl fmt::Display for ReportStatus {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[doc = r" External input coverage and caller-supplied non-posted outcome accounting."]
#[doc = r""]
#[doc = r" [`Self::new`] retains every supplied detailed issue in order without"]
#[doc = r" deduplication. [`Self::from_summary`] instead retains bounded aggregate"]
#[doc = r" counts and a reference to the caller's complete durable audit record. The"]
#[doc = r" two representations are mutually exclusive. This type performs no source"]
#[doc = r" discovery or journalization and does not infer source coverage from journal"]
#[doc = r" or row counts."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportCoverage {
    input: InputCoverage,
    issues: Vec<ReportIssue>,
    summary: Option<ReportIssueSummary>,
}

impl ReportCoverage {
    #[doc = r" Combines explicit input coverage with all non-posted outcomes."]
    #[must_use]
    pub const fn new(input: InputCoverage, issues: Vec<ReportIssue>) -> Self {
        Self {
            input,
            issues,
            summary: None,
        }
    }

    #[doc = r" Combines explicit input coverage with bounded aggregate outcome counts."]
    #[doc = r""]
    #[doc = r" The summary's audit reference must identify an externally persisted"]
    #[doc = r" complete issue record. This constructor does not persist or validate the"]
    #[doc = r" referenced record."]
    #[must_use]
    pub const fn from_summary(input: InputCoverage, summary: ReportIssueSummary) -> Self {
        Self {
            input,
            issues: Vec::new(),
            summary: Some(summary),
        }
    }

    #[doc = "Records known missing attribution without discarding existing issue detail."]
    pub fn mark_partial(&mut self) {
        self.input = InputCoverage::Partial;
    }

    #[doc = r" Returns the caller's source coverage assertion."]
    #[must_use]
    pub const fn input(&self) -> InputCoverage {
        self.input
    }

    #[doc = r" Returns every detailed non-posted outcome supplied to [`Self::new`]."]
    #[doc = r""]
    #[doc = r" Aggregate coverage created by [`Self::from_summary`] returns an empty"]
    #[doc = r" slice; use [`Self::summary`] and its audit reference instead."]
    #[must_use]
    pub fn issues(&self) -> &[ReportIssue] {
        &self.issues
    }

    #[doc = r" Returns bounded aggregate outcome accounting, when supplied."]
    #[must_use]
    pub const fn summary(&self) -> Option<&ReportIssueSummary> {
        self.summary.as_ref()
    }

    #[doc = r" Derives status from source coverage and unresolved outcomes in `O(n)` time."]
    #[doc = r""]
    #[doc = r" A known failure or review item makes even unknown coverage incomplete."]
    #[doc = r" Explained skips do not establish coverage and do not block a report whose"]
    #[doc = r" input is otherwise known complete."]
    #[must_use]
    pub fn status(&self) -> ReportStatus {
        if self.input == InputCoverage::Partial
            || self
                .summary
                .as_ref()
                .is_some_and(|summary| summary.needs_review > 0 || summary.failed > 0)
            || self
                .issues
                .iter()
                .any(|issue| issue.kind != ReportIssueKind::Skipped)
        {
            return ReportStatus::Incomplete;
        }
        match self.input {
            InputCoverage::Complete => ReportStatus::Complete,
            InputCoverage::Partial => ReportStatus::Incomplete,
            InputCoverage::Unknown => ReportStatus::Unknown,
        }
    }
}

#[doc = r" Invalid audit context for a non-posted source outcome."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum CoverageError {
    #[doc = r" A source reference or explanation is empty."]
    #[error("report issue {field} must not be empty")]
    EmptyText {
        #[doc = r" Invalid field name."]
        field: &'static str,
    },
    #[doc = r" A source reference or explanation has surrounding whitespace."]
    #[error("report issue {field} must be trimmed")]
    UntrimmedText {
        #[doc = r" Invalid field name."]
        field: &'static str,
    },
    #[doc = r" A source reference or explanation contains a control character."]
    #[error("report issue {field} must not contain control characters")]
    ControlCharacter {
        #[doc = r" Invalid field name."]
        field: &'static str,
    },
    #[doc = r" A source reference or explanation exceeds the explicit byte limit."]
    #[error("report issue {field} is {actual_bytes} bytes; maximum is {max_bytes}")]
    TextTooLong {
        #[doc = r" Invalid field name."]
        field: &'static str,
        #[doc = r" Supplied UTF-8 byte length."]
        actual_bytes: usize,
        #[doc = r" Largest permitted UTF-8 byte length."]
        max_bytes: usize,
    },
}

fn validate_text(text: &str, field: &'static str) -> Result<(), CoverageError> {
    if text.is_empty() {
        return Err(CoverageError::EmptyText { field });
    }
    if text.len() > MAX_ISSUE_TEXT_BYTES {
        return Err(CoverageError::TextTooLong {
            field,
            actual_bytes: text.len(),
            max_bytes: MAX_ISSUE_TEXT_BYTES,
        });
    }
    if text.trim() != text {
        return Err(CoverageError::UntrimmedText { field });
    }
    if text.chars().any(char::is_control) {
        return Err(CoverageError::ControlCharacter { field });
    }
    Ok(())
}


mod issues;
pub use issues::{ReportIssue, ReportIssueKind, ReportIssueSummary};
