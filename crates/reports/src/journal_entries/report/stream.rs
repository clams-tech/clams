#![doc = r" Streaming journal entries report with its limits and summary."]

use std::sync::Arc;

use super::{JournalAnnotation, JournalEntryBatch, ReportError, ReportRange, project_rows};
use crate::{ReportCoverage, ReportMetadata};
use clams_ledger::{JournalGroup, JournalId, Timestamp};

#[doc = r" Work limits for a bounded journal report stream."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReportStreamLimits {
    journals: u64,
    rows: u64,
    postings_per_journal: usize,
}

impl ReportStreamLimits {
    #[doc = r" Creates non-zero stream limits."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`ReportError::InvalidStreamLimit`] when any limit is zero."]
    pub const fn try_new(
        max_journals: u64,
        max_rows: u64,
        max_postings_per_journal: usize,
    ) -> Result<Self, ReportError> {
        if max_journals == 0 || max_rows == 0 || max_postings_per_journal == 0 {
            return Err(ReportError::InvalidStreamLimit);
        }
        Ok(Self {
            journals: max_journals,
            rows: max_rows,
            postings_per_journal: max_postings_per_journal,
        })
    }

    #[doc = r" Returns the inclusive input journal count limit."]
    #[must_use]
    pub const fn max_journals(self) -> u64 {
        self.journals
    }

    #[doc = r" Returns the inclusive selected posting row count limit."]
    #[must_use]
    pub const fn max_rows(self) -> u64 {
        self.rows
    }

    #[doc = r" Returns the inclusive posting count limit for one whole journal."]
    #[must_use]
    pub const fn max_postings_per_journal(self) -> usize {
        self.postings_per_journal
    }
}

#[doc = r" Counts and coverage returned after a complete report stream."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalEntriesStreamSummary {
    journal_count: u64,
    row_count: u64,
    range: ReportRange,
    coverage: ReportCoverage,
}

impl JournalEntriesStreamSummary {
    #[doc = r" Returns the number of selected whole journals."]
    #[must_use]
    pub const fn journal_count(&self) -> u64 {
        self.journal_count
    }

    #[doc = r" Returns the number of selected posting rows."]
    #[must_use]
    pub const fn row_count(&self) -> u64 {
        self.row_count
    }

    #[doc = r" Returns the requested half-open range."]
    #[must_use]
    pub const fn range(&self) -> ReportRange {
        self.range
    }

    #[doc = r" Returns the caller-supplied input coverage."]
    #[must_use]
    pub const fn coverage(&self) -> &ReportCoverage {
        &self.coverage
    }
}

#[doc = r" Stateful bounded projection over a stable report-order journal scan."]
#[doc = r""]
#[doc = r" The source must be an immutable generation ordered by timestamp and then"]
#[doc = r" journal ID, and must enforce global journal-ID uniqueness. This projector"]
#[doc = r" verifies the ordering it can observe without retaining an ID set that grows"]
#[doc = r" with the whole journal. Returned batches are provisional until [`Self::finish`]"]
#[doc = r" succeeds; callers should stage them under a build or uniquely named export."]
#[derive(Debug)]
pub struct JournalEntriesProjector {
    range: ReportRange,
    coverage: ReportCoverage,
    limits: ReportStreamLimits,
    input_count: u64,
    journal_count: u64,
    row_count: u64,
    last_order: Option<(Timestamp, JournalId)>,
    failed: bool,
}

impl JournalEntriesProjector {
    #[doc = r" Starts a bounded projection over one immutable journal generation."]
    #[must_use]
    pub const fn new(
        range: ReportRange,
        coverage: ReportCoverage,
        limits: ReportStreamLimits,
    ) -> Self {
        Self {
            range,
            coverage,
            limits,
            input_count: 0,
            journal_count: 0,
            row_count: 0,
            last_order: None,
            failed: false,
        }
    }

    #[doc = r" Validates and projects one complete journal without an annotation."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns the errors of [`Self::project_annotated`]."]
    pub fn project(
        &mut self,
        journal: &JournalGroup,
        metadata: &ReportMetadata,
    ) -> Result<Option<JournalEntryBatch>, ReportError> {
        self.project_annotated(journal, metadata, &JournalAnnotation::default())
    }

    #[doc = r" Validates and projects one complete journal, retaining no earlier rows."]
    #[doc = r""]
    #[doc = r" Every returned row carries `annotation`; it never affects selection or amounts."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns a count, journal-size, ordering, metadata, or precision error."]
    #[doc = r" Any error permanently invalidates this stream; later calls and"]
    #[doc = r" [`Self::finish`] return [`ReportError::StreamFailed`]."]
    pub fn project_annotated(
        &mut self,
        journal: &JournalGroup,
        metadata: &ReportMetadata,
        annotation: &JournalAnnotation,
    ) -> Result<Option<JournalEntryBatch>, ReportError> {
        if self.failed {
            return Err(ReportError::StreamFailed);
        }
        let result = self.project_next(journal, metadata, annotation);
        self.failed = result.is_err();
        result
    }

    fn project_next(
        &mut self,
        journal: &JournalGroup,
        metadata: &ReportMetadata,
        annotation: &JournalAnnotation,
    ) -> Result<Option<JournalEntryBatch>, ReportError> {
        self.input_count =
            self.input_count
                .checked_add(1)
                .ok_or(ReportError::StreamLimitExceeded {
                    resource: "input journals",
                    limit: self.limits.journals,
                })?;
        if self.input_count > self.limits.journals {
            return Err(ReportError::StreamLimitExceeded {
                resource: "input journals",
                limit: self.limits.journals,
            });
        }
        if journal.postings().len() > self.limits.postings_per_journal {
            return Err(ReportError::JournalPostingLimitExceeded {
                journal_id: journal.id().clone(),
                limit: self.limits.postings_per_journal,
                actual: journal.postings().len(),
            });
        }

        let order = (journal.timestamp(), journal.id().clone());
        if let Some(previous) = &self.last_order
            && order <= *previous
        {
            if order.1 == previous.1 {
                return Err(ReportError::DuplicateJournal {
                    journal_id: order.1,
                });
            }
            return Err(ReportError::OutOfOrderJournal {
                previous_timestamp: previous.0,
                previous_journal_id: previous.1.clone(),
                timestamp: order.0,
                journal_id: order.1,
            });
        }
        self.last_order = Some(order);

        if !self.range.contains(journal.timestamp()) {
            return Ok(None);
        }

        let mut rows = Vec::new();
        project_rows(journal, metadata, &Arc::new(annotation.clone()), &mut rows)?;
        let next_journal_count =
            self.journal_count
                .checked_add(1)
                .ok_or(ReportError::StreamLimitExceeded {
                    resource: "journals",
                    limit: self.limits.journals,
                })?;
        let next_row_count = self
            .row_count
            .checked_add(u64::try_from(rows.len()).map_err(|source| {
                ReportError::RowCountConversion {
                    journal_id: journal.id().clone(),
                    source,
                }
            })?)
            .ok_or(ReportError::StreamLimitExceeded {
                resource: "rows",
                limit: self.limits.rows,
            })?;
        if next_journal_count > self.limits.journals {
            return Err(ReportError::StreamLimitExceeded {
                resource: "journals",
                limit: self.limits.journals,
            });
        }
        if next_row_count > self.limits.rows {
            return Err(ReportError::StreamLimitExceeded {
                resource: "rows",
                limit: self.limits.rows,
            });
        }
        self.journal_count = next_journal_count;
        self.row_count = next_row_count;
        Ok(Some(JournalEntryBatch {
            journal_id: journal.id().clone(),
            timestamp: journal.timestamp(),
            rows,
        }))
    }

    #[doc = r" Completes the scan and returns its counts and coverage."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`ReportError::StreamFailed`] if any input was rejected. All"]
    #[doc = r" previously returned batches must then be discarded, not published."]
    pub fn finish(self) -> Result<JournalEntriesStreamSummary, ReportError> {
        if self.failed {
            return Err(ReportError::StreamFailed);
        }
        Ok(JournalEntriesStreamSummary {
            journal_count: self.journal_count,
            row_count: self.row_count,
            range: self.range,
            coverage: self.coverage,
        })
    }
}
