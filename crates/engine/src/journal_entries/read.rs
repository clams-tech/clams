#![doc = "Builds a bounded whole-journal report from one accepted generation and read snapshot."]

use std::mem::{size_of, size_of_val};

use clams_ledger::{JournalGroup, PostingId};
use clams_reports::{
    MAX_METADATA_TEXT_BYTES,
    journal_entries::{
        AnnotatedJournal, JournalAnnotation, JournalEntryRow, ReportStreamLimits,
        build_annotated_journal_entries_report,
    },
};
use clams_storage_sqlite::api::StorageError;
use clams_storage_sqlite::api::journal::{
    JournalEvent, JournalExcludedFilter, JournalPageOrder, JournalPageQuery, JournalReportQuery,
};

use crate::{CancellationToken, EngineRead, JournalEntriesReadError, effective_journal};

use super::{JournalEntriesReceipt, JournalEntriesRequest};

#[derive(Debug, Clone, Copy)]
pub(crate) struct JournalScanSummary {
    pub scanned: u64,
    pub selected: u64,
    pub excluded: u64,
}

impl EngineRead<'_> {
    #[doc = " Builds a bounded whole-journal report from one accepted generation and read snapshot."]
    #[doc = ""]
    #[doc = " Catalogue labels, account overrides, exclusions and retained build evidence all"]
    #[doc = " come from this same root view. The report range is inclusive at `from` and exclusive"]
    #[doc = " at `to`. Every in-range journal, including an excluded one, consumes the scan bound."]
    #[doc = ""]
    #[doc = " # Errors"]
    #[doc = " Returns selection, metadata, evidence, journal decoding, report limit, cancellation,"]
    #[doc = " or projection errors without returning a partial report."]
    pub fn journal_entries(
        &self,
        request: &JournalEntriesRequest,
        cancellation: &CancellationToken,
    ) -> Result<JournalEntriesReceipt, JournalEntriesReadError> {
        self.journal_entries_selected(request, &JournalPageQuery::default(), cancellation)
    }

    #[doc = " Builds the report of [`Self::journal_entries`] restricted to the whole journals that"]
    #[doc = " `selection` selects, with the same filters `journals list` applies."]
    #[doc = ""]
    #[doc = " `request.range` bounds the report; the selection's time bounds and cursor are not read."]
    #[doc = " An unselected journal is scanned, so it consumes the scan bound, but it is neither"]
    #[doc = " selected nor counted as excluded. Rows of selected journals carry their tags and note."]
    #[doc = ""]
    #[doc = " # Errors"]
    #[doc = " Returns an invalid selection or the errors of [`Self::journal_entries`]."]
    pub fn journal_entries_selected(
        &self,
        request: &JournalEntriesRequest,
        selection: &JournalPageQuery,
        cancellation: &CancellationToken,
    ) -> Result<JournalEntriesReceipt, JournalEntriesReadError> {
        if request.max_materialized_bytes == 0 {
            return Err(JournalEntriesReadError::Limit {
                resource: "materialized report bytes",
                limit: 0,
            });
        }
        let context = super::prepare(self, cancellation)?;
        let mut journals = Vec::new();
        let mut row_count = 0_u64;
        let mut selected_count = 0_u64;
        let mut materialized_bytes = 0_u64;
        let limits = request.limits;
        let scan = visit_effective_journals(
            self,
            request,
            selection,
            cancellation,
            |journal, annotation| {
                if journal.postings().len() > limits.max_postings_per_journal() {
                    return Err(JournalEntriesReadError::Limit {
                        resource: "postings per journal",
                        limit: u64::try_from(limits.max_postings_per_journal()).unwrap_or(u64::MAX),
                    });
                }
                selected_count =
                    selected_count
                        .checked_add(1)
                        .ok_or(JournalEntriesReadError::Limit {
                            resource: "selected journals",
                            limit: limits.max_journals(),
                        })?;
                if selected_count > limits.max_journals() {
                    return Err(JournalEntriesReadError::Limit {
                        resource: "selected journals",
                        limit: limits.max_journals(),
                    });
                }
                let posting_count = u64::try_from(journal.postings().len()).or(Err(
                    JournalEntriesReadError::Limit {
                        resource: "posting rows",
                        limit: limits.max_rows(),
                    },
                ))?;
                row_count =
                    row_count
                        .checked_add(posting_count)
                        .ok_or(JournalEntriesReadError::Limit {
                            resource: "posting rows",
                            limit: limits.max_rows(),
                        })?;
                if row_count > limits.max_rows() {
                    return Err(JournalEntriesReadError::Limit {
                        resource: "posting rows",
                        limit: limits.max_rows(),
                    });
                }
                let journal_bytes =
                    materialized_journal_and_rows_bytes(journal, annotation, &context.metadata)?;
                materialized_bytes = materialized_bytes.checked_add(journal_bytes).ok_or(
                    JournalEntriesReadError::Limit {
                        resource: "materialized report bytes",
                        limit: request.max_materialized_bytes,
                    },
                )?;
                if materialized_bytes > request.max_materialized_bytes {
                    return Err(JournalEntriesReadError::Limit {
                        resource: "materialized report bytes",
                        limit: request.max_materialized_bytes,
                    });
                }
                journals.push(AnnotatedJournal {
                    journal: journal.clone(),
                    annotation: annotation.clone(),
                });
                Ok(())
            },
        )?;
        let report = build_annotated_journal_entries_report(
            &journals,
            &context.metadata,
            request.range,
            context.coverage.clone(),
        )?;
        let issue_evidence_complete = context.evidence.summary.evidence_complete();
        Ok(JournalEntriesReceipt {
            report,
            generation: context.generation.generation,
            root_revision: context.root_revision,
            published: context.generation,
            coverage: context.coverage,
            issues: context.evidence.issues,
            issue_evidence_complete,
            scanned_journals: scan.scanned,
            excluded_journals: scan.excluded,
        })
    }
}

#[doc = " Charges both the retained cloned input and the report rows it can produce."]
#[doc = " The charge includes struct storage and owned text payloads, with two reference"]
#[doc = " slots per group for report validation and ordering. Metadata strings are charged"]
#[doc = " at their validated lengths; absent references use the report metadata text limit"]
#[doc = " so the later projection error does not bypass the resource check."]
fn materialized_journal_and_rows_bytes(
    journal: &JournalGroup,
    annotation: &JournalAnnotation,
    metadata: &clams_reports::ReportMetadata,
) -> Result<u64, JournalEntriesReadError> {
    let mut bytes = 0_u64;
    add_bytes(&mut bytes, size_of_val(annotation))?;
    for tag in annotation.tags() {
        add_bytes(&mut bytes, size_of::<String>().saturating_add(tag.len()))?;
    }
    add_bytes(&mut bytes, annotation.note().map_or(0, str::len))?;
    add_bytes(&mut bytes, annotation.event_id().map_or(0, str::len))?;
    add_bytes(&mut bytes, size_of::<JournalGroup>())?;
    add_bytes(&mut bytes, journal.id().as_str().len())?;
    add_bytes(&mut bytes, size_of_val(journal.postings()))?;
    add_bytes(&mut bytes, size_of_val(journal.totals()))?;
    add_bytes(&mut bytes, size_of::<[&JournalGroup; 2]>())?;

    let journal_id_bytes = journal.id().as_str().len();
    for posting in journal.postings() {
        let line_id_bytes = posting.line_id().as_str().len();
        add_bytes(&mut bytes, line_id_bytes)?;
        add_bytes(&mut bytes, size_of::<JournalEntryRow>())?;
        add_bytes(&mut bytes, journal_id_bytes)?;
        add_bytes(&mut bytes, line_id_bytes)?;
        add_bytes(
            &mut bytes,
            PostingId::new(journal.id(), posting.line_id())
                .as_str()
                .len(),
        )?;
        add_bytes(
            &mut bytes,
            metadata
                .account(posting.account_id())
                .map_or(MAX_METADATA_TEXT_BYTES, |value| value.label().len()),
        )?;
        add_bytes(
            &mut bytes,
            metadata
                .connection(posting.connection_id())
                .map_or(MAX_METADATA_TEXT_BYTES, |value| value.label().len()),
        )?;
        add_bytes(
            &mut bytes,
            metadata
                .connection(posting.connection_id())
                .and_then(|value| value.network())
                .map_or(0, str::len),
        )?;
        let asset = metadata.asset(posting.asset_id());
        add_bytes(
            &mut bytes,
            asset.map_or(MAX_METADATA_TEXT_BYTES, |value| value.code().len()),
        )?;
        add_bytes(
            &mut bytes,
            asset.map_or(MAX_METADATA_TEXT_BYTES, |value| value.unit().len()),
        )?;
    }
    Ok(bytes)
}

fn add_bytes(total: &mut u64, bytes: usize) -> Result<(), JournalEntriesReadError> {
    let bytes = u64::try_from(bytes).or(Err(JournalEntriesReadError::Limit {
        resource: "materialized report bytes",
        limit: u64::MAX,
    }))?;
    *total = total
        .checked_add(bytes)
        .ok_or(JournalEntriesReadError::Limit {
            resource: "materialized report bytes",
            limit: u64::MAX,
        })?;
    Ok(())
}

pub(crate) fn visit_effective_journals(
    read: &EngineRead<'_>,
    request: &JournalEntriesRequest,
    selection: &JournalPageQuery,
    cancellation: &CancellationToken,
    mut visit: impl FnMut(&JournalGroup, &JournalAnnotation) -> Result<(), JournalEntriesReadError>,
) -> Result<JournalScanSummary, JournalEntriesReadError> {
    selection
        .validate()
        .map_err(|error| StorageError::InvalidInput(error.to_string()))?;
    let reader = crate::EngineJournalRead::open(
        read,
        super::context::read_limits(
            request.limits.max_journals(),
            request.limits.max_rows(),
            request.limits.max_postings_per_journal(),
        ),
    )?;
    let mut summary = JournalScanSummary {
        scanned: 0,
        selected: 0,
        excluded: 0,
    };
    if has_selection_filter(selection) {
        let mut page_query = selection.clone();
        page_query.time_from = request.range.start();
        page_query.time_to = request.range.end();
        page_query.after = None;
        page_query.order = JournalPageOrder::Ascending;
        loop {
            super::context::check_cancelled(cancellation)?;
            let page = reader.page(&page_query)?;
            visit_items(
                &page.items,
                request.limits,
                selection,
                cancellation,
                &mut summary,
                &mut visit,
            )?;
            page_query.after = page.next;
            if page_query.after.is_none() {
                break;
            }
        }
        return Ok(summary);
    }
    let mut query = JournalReportQuery {
        time_from: request.range.start(),
        time_to: request.range.end(),
        account_id: selection.account_id,
        connection_id: selection.connection_id,
        asset_ids: selection.asset_ids.clone(),
        after: None,
    };
    loop {
        super::context::check_cancelled(cancellation)?;
        let page = reader.report_page(&query)?;
        visit_items(
            &page.items,
            request.limits,
            selection,
            cancellation,
            &mut summary,
            &mut visit,
        )?;
        query.after = page.next;
        if query.after.is_none() {
            break;
        }
    }
    Ok(summary)
}

fn has_selection_filter(selection: &JournalPageQuery) -> bool {
    selection.kind.is_some()
        || !selection.tags.is_empty()
        || !selection.tags_any.is_empty()
        || !selection.has_fields.is_empty()
        || selection.excluded != JournalExcludedFilter::Include
        || selection.event_id.is_some()
        || selection.note_contains.is_some()
        || selection.search.is_some()
        || selection.min_amount.is_some()
        || selection.max_amount.is_some()
}

fn visit_items(
    items: &[JournalEvent],
    limits: ReportStreamLimits,
    selection: &JournalPageQuery,
    cancellation: &CancellationToken,
    summary: &mut JournalScanSummary,
    visit: &mut impl FnMut(&JournalGroup, &JournalAnnotation) -> Result<(), JournalEntriesReadError>,
) -> Result<(), JournalEntriesReadError> {
    for event in items {
        super::context::check_cancelled(cancellation)?;
        summary.scanned = summary
            .scanned
            .checked_add(1)
            .ok_or(JournalEntriesReadError::Limit {
                resource: "scanned journals",
                limit: limits.max_journals(),
            })?;
        if summary.scanned > limits.max_journals() {
            return Err(JournalEntriesReadError::Limit {
                resource: "scanned journals",
                limit: limits.max_journals(),
            });
        }
        match effective_journal(event)? {
            Some(journal)
                if selection.selects_event(journal.id().as_str(), &event.kind, &event.metadata) =>
            {
                let annotation = JournalAnnotation::new(
                    Some(event.metadata.event_id.to_string()),
                    event.metadata.tags.clone(),
                    event.metadata.note.clone(),
                );
                visit(&journal, &annotation)?;
                summary.selected =
                    summary
                        .selected
                        .checked_add(1)
                        .ok_or(JournalEntriesReadError::Limit {
                            resource: "selected journals",
                            limit: limits.max_journals(),
                        })?;
            }
            Some(_) => {}
            None => {
                summary.excluded =
                    summary
                        .excluded
                        .checked_add(1)
                        .ok_or(JournalEntriesReadError::Limit {
                            resource: "excluded journals",
                            limit: limits.max_journals(),
                        })?;
            }
        }
    }
    Ok(())
}
