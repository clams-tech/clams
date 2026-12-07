#![doc = "Streams effective journals over a report range and selection filter."]

use std::ops::ControlFlow;

use clams_ledger::JournalGroup;
use clams_reports::journal_entries::{JournalAnnotation, ReportStreamLimits};
use clams_storage_sqlite::api::StorageError;
use clams_storage_sqlite::api::journal::{
    JournalEvent, JournalExcludedFilter, JournalPageOrder, JournalPageQuery, JournalReportQuery,
};

use crate::{CancellationToken, EngineRead, JournalEntriesReadError, effective_journal};

use super::JournalEntriesRequest;

#[derive(Debug, Clone, Copy)]
pub(crate) struct JournalScanSummary {
    pub scanned: u64,
    pub selected: u64,
    pub excluded: u64,
}

pub(crate) fn visit_effective_journals(
    read: &EngineRead<'_>,
    request: &JournalEntriesRequest,
    selection: &JournalPageQuery,
    cancellation: &CancellationToken,
    mut visit: impl FnMut(&JournalGroup, &JournalAnnotation) -> Result<(), JournalEntriesReadError>,
) -> Result<JournalScanSummary, JournalEntriesReadError> {
    visit_effective_journals_while(
        read,
        request,
        selection,
        cancellation,
        |journal, annotation| {
            visit(journal, annotation)?;
            Ok(ControlFlow::Continue(()))
        },
    )
}

pub(crate) fn visit_effective_journals_while(
    read: &EngineRead<'_>,
    request: &JournalEntriesRequest,
    selection: &JournalPageQuery,
    cancellation: &CancellationToken,
    mut visit: impl FnMut(
        &JournalGroup,
        &JournalAnnotation,
    ) -> Result<ControlFlow<()>, JournalEntriesReadError>,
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
            let flow = visit_items(
                &page.items,
                request.limits,
                selection,
                cancellation,
                &mut summary,
                &mut visit,
            )?;
            if flow.is_break() {
                break;
            }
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
        let flow = visit_items(
            &page.items,
            request.limits,
            selection,
            cancellation,
            &mut summary,
            &mut visit,
        )?;
        if flow.is_break() {
            break;
        }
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
    visit: &mut impl FnMut(
        &JournalGroup,
        &JournalAnnotation,
    ) -> Result<ControlFlow<()>, JournalEntriesReadError>,
) -> Result<ControlFlow<()>, JournalEntriesReadError> {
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
                let flow = visit(&journal, &annotation)?;
                summary.selected =
                    summary
                        .selected
                        .checked_add(1)
                        .ok_or(JournalEntriesReadError::Limit {
                            resource: "selected journals",
                            limit: limits.max_journals(),
                        })?;
                if flow.is_break() {
                    return Ok(ControlFlow::Break(()));
                }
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
    Ok(ControlFlow::Continue(()))
}
