#![doc = "Streams one bounded row page of journal entries without materializing the whole date range."]

use std::ops::ControlFlow;

use clams_ledger::JournalGroup;
use clams_reports::ReportMetadata;
use clams_reports::journal_entries::{
    AnnotatedJournal, JournalAnnotation, build_annotated_journal_entries_report,
};
use clams_storage_sqlite::api::journal::JournalPageQuery;

use crate::{CancellationToken, EngineRead, JournalEntriesReadError};

use super::read::materialized_journal_and_rows_bytes;
use super::scan::visit_effective_journals_while;
use super::{JournalEntriesReceipt, JournalEntriesRequest};

#[doc = "One streamed page of journal entries with its local slice offset and continuation flag."]
#[derive(Debug)]
pub struct JournalEntriesPageReceipt {
    #[doc = "The projected report containing the journals overlapping the requested row window."]
    pub receipt: JournalEntriesReceipt,
    #[doc = "Start index within `receipt.report.rows()` for the requested page."]
    pub page_row_start: usize,
    #[doc = "Maximum rows to display from `page_row_start`."]
    pub page_row_limit: Option<usize>,
    #[doc = "Whether at least one posting row exists beyond the returned page."]
    pub has_more: bool,
}

struct PageCollector {
    journals: Vec<AnnotatedJournal>,
    seen_rows: usize,
    first_journal_row_start: usize,
    materialized_bytes: u64,
    has_more: bool,
    row_offset: usize,
    target_end: Option<usize>,
    max_postings: usize,
    max_bytes: u64,
}

impl PageCollector {
    fn new(
        row_offset: usize,
        row_limit: Option<usize>,
        max_postings: usize,
        max_bytes: u64,
    ) -> Self {
        Self {
            journals: Vec::new(),
            seen_rows: 0,
            first_journal_row_start: 0,
            materialized_bytes: 0,
            has_more: false,
            row_offset,
            target_end: row_limit.map(|limit| row_offset.saturating_add(limit)),
            max_postings,
            max_bytes,
        }
    }

    fn visit(
        &mut self,
        journal: &JournalGroup,
        annotation: &JournalAnnotation,
        metadata: &ReportMetadata,
    ) -> Result<ControlFlow<()>, JournalEntriesReadError> {
        let count = journal.postings().len();
        if count > self.max_postings {
            return Err(JournalEntriesReadError::Limit {
                resource: "postings per journal",
                limit: u64::try_from(self.max_postings).unwrap_or(u64::MAX),
            });
        }
        let next_seen = self.seen_rows.saturating_add(count);
        if next_seen <= self.row_offset {
            self.seen_rows = next_seen;
            return Ok(ControlFlow::Continue(()));
        }
        if self.target_end.is_some_and(|end| self.seen_rows >= end) {
            self.has_more = true;
            return Ok(ControlFlow::Break(()));
        }
        if self.journals.is_empty() {
            self.first_journal_row_start = self.seen_rows;
        }
        self.charge_bytes(journal, annotation, metadata)?;
        self.journals.push(AnnotatedJournal {
            journal: journal.clone(),
            annotation: annotation.clone(),
        });
        self.seen_rows = next_seen;
        if self.target_end.is_some_and(|end| self.seen_rows > end) {
            self.has_more = true;
            return Ok(ControlFlow::Break(()));
        }
        Ok(ControlFlow::Continue(()))
    }

    fn charge_bytes(
        &mut self,
        journal: &JournalGroup,
        annotation: &JournalAnnotation,
        metadata: &ReportMetadata,
    ) -> Result<(), JournalEntriesReadError> {
        let bytes = materialized_journal_and_rows_bytes(journal, annotation, metadata)?;
        self.materialized_bytes =
            self.materialized_bytes
                .checked_add(bytes)
                .ok_or(JournalEntriesReadError::Limit {
                    resource: "materialized report bytes",
                    limit: self.max_bytes,
                })?;
        if self.materialized_bytes > self.max_bytes {
            return Err(JournalEntriesReadError::Limit {
                resource: "materialized report bytes",
                limit: self.max_bytes,
            });
        }
        Ok(())
    }
}

impl EngineRead<'_> {
    #[doc = "Streams only the journals needed to cover `[row_offset..row_offset + row_limit]`."]
    #[doc = ""]
    #[doc = "Unlike [`Self::journal_entries_selected`], this stops scanning as soon as enough rows"]
    #[doc = "have been materialized to satisfy the page and determine whether another page follows."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns selection, metadata, evidence, decoding, report limit, cancellation or projection errors."]
    pub fn journal_entries_page_selected(
        &self,
        request: &JournalEntriesRequest,
        selection: &JournalPageQuery,
        row_offset: usize,
        row_limit: Option<usize>,
        cancellation: &CancellationToken,
    ) -> Result<JournalEntriesPageReceipt, JournalEntriesReadError> {
        if request.max_materialized_bytes == 0 {
            return Err(JournalEntriesReadError::Limit {
                resource: "materialized report bytes",
                limit: 0,
            });
        }
        let context = super::prepare(self, cancellation)?;
        let mut collector = PageCollector::new(
            row_offset,
            row_limit,
            request.limits.max_postings_per_journal(),
            request.max_materialized_bytes,
        );
        let scan = visit_effective_journals_while(
            self,
            request,
            selection,
            cancellation,
            |journal, annotation| collector.visit(journal, annotation, &context.metadata),
        )?;
        let report = build_annotated_journal_entries_report(
            &collector.journals,
            &context.metadata,
            request.range,
            context.coverage.clone(),
        )?;
        let page_row_start = row_offset.saturating_sub(collector.first_journal_row_start);
        let has_more = collector.has_more
            || row_limit
                .is_some_and(|limit| report.rows().len() > page_row_start.saturating_add(limit));
        let issue_evidence_complete = context.evidence.summary.evidence_complete();
        let receipt = JournalEntriesReceipt {
            report,
            generation: context.generation.generation,
            root_revision: context.root_revision,
            published: context.generation,
            coverage: context.coverage,
            issues: context.evidence.issues,
            issue_evidence_complete,
            scanned_journals: scan.scanned,
            excluded_journals: scan.excluded,
        };
        Ok(JournalEntriesPageReceipt {
            receipt,
            page_row_start,
            page_row_limit: row_limit,
            has_more,
        })
    }
}
