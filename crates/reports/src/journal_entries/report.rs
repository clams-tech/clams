#![doc = r" Pure projection of validated journals into journal-entry report rows."]

use std::sync::Arc;

use clams_ledger::{JournalGroup, PostingId};

use crate::{ReportCoverage, ReportMetadata};

#[doc = r" Half-open UTC range selecting whole journals; see [`clams_ledger::TimeRange`]."]
pub type ReportRange = clams_ledger::TimeRange;

#[doc = r" Projects validated journals into deterministic, metadata-enriched rows."]
#[doc = r""]
#[doc = r" Duplicate journal identities are rejected across every supplied group,"]
#[doc = r" including groups outside `range`, so the result never silently selects one"]
#[doc = r" of several versions. Selected groups remain intact, and their rows are"]
#[doc = r" ordered by timestamp, journal ID, and line ID. The projection performs no"]
#[doc = r" amount conversion, summation, reclassification, or mutation of its inputs."]
#[doc = r""]
#[doc = r" For `g` groups, `p` selected postings, and at most `m` metadata records of"]
#[doc = r" each kind, construction takes `O(g log g + p log m)` time and `O(g + p)`"]
#[doc = r" auxiliary memory. Identifier and text comparison costs depend on their"]
#[doc = r" lengths. Callers must bound materialized journal and metadata inputs at"]
#[doc = r" ingestion according to their own workflow."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns [`ReportError`] for duplicate journal identities, missing metadata"]
#[doc = r" referenced by a selected posting, or an amount precision that differs from"]
#[doc = r" its asset's declared precision."]
pub fn build_journal_entries_report(
    journals: &[JournalGroup],
    metadata: &ReportMetadata,
    range: ReportRange,
    coverage: ReportCoverage,
) -> Result<JournalEntriesReport, ReportError> {
    let unannotated = Arc::new(JournalAnnotation::default());
    let inputs = journals
        .iter()
        .map(|journal| (journal, Arc::clone(&unannotated)))
        .collect::<Vec<_>>();
    build_report(&inputs, metadata, range, coverage)
}

#[doc = r" Projects journals like [`build_journal_entries_report`], carrying each journal's"]
#[doc = r" annotation into its rows."]
#[doc = r""]
#[doc = r" Annotations never change selection, ordering, amounts, or coverage."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns the same errors as [`build_journal_entries_report`]."]
pub fn build_annotated_journal_entries_report(
    journals: &[AnnotatedJournal],
    metadata: &ReportMetadata,
    range: ReportRange,
    coverage: ReportCoverage,
) -> Result<JournalEntriesReport, ReportError> {
    let inputs = journals
        .iter()
        .map(|entry| (&entry.journal, Arc::new(entry.annotation.clone())))
        .collect::<Vec<_>>();
    build_report(&inputs, metadata, range, coverage)
}

fn build_report(
    journals: &[(&JournalGroup, Arc<JournalAnnotation>)],
    metadata: &ReportMetadata,
    range: ReportRange,
    coverage: ReportCoverage,
) -> Result<JournalEntriesReport, ReportError> {
    validate_unique_journal_ids(journals.iter().map(|(journal, _)| *journal))?;

    let mut selected = journals
        .iter()
        .filter(|(journal, _)| range.contains(journal.timestamp()))
        .collect::<Vec<_>>();
    selected.sort_by(|(left, _), (right, _)| {
        left.timestamp()
            .cmp(&right.timestamp())
            .then_with(|| left.id().cmp(right.id()))
    });

    let mut rows = Vec::new();
    for (journal, annotation) in &selected {
        project_rows(journal, metadata, annotation, &mut rows)?;
    }

    Ok(JournalEntriesReport {
        rows,
        journal_count: selected.len(),
        range,
        coverage,
    })
}

fn project_rows(
    journal: &JournalGroup,
    metadata: &ReportMetadata,
    annotation: &Arc<JournalAnnotation>,
    rows: &mut Vec<JournalEntryRow>,
) -> Result<(), ReportError> {
    rows.reserve(journal.postings().len());
    for posting in journal.postings() {
        let account = metadata.account(posting.account_id()).ok_or_else(|| {
            ReportError::MissingAccountMetadata {
                journal_id: journal.id().clone(),
                line_id: posting.line_id().clone(),
                account_id: posting.account_id(),
            }
        })?;
        let asset = metadata.asset(posting.asset_id()).ok_or_else(|| {
            ReportError::MissingAssetMetadata {
                journal_id: journal.id().clone(),
                line_id: posting.line_id().clone(),
                asset_id: posting.asset_id(),
            }
        })?;
        let connection = metadata
            .connection(posting.connection_id())
            .ok_or_else(|| ReportError::MissingConnectionMetadata {
                journal_id: journal.id().clone(),
                line_id: posting.line_id().clone(),
                connection_id: posting.connection_id(),
            })?;

        let expected = asset.precision();
        let actual = posting.amount().precision();
        if actual != expected {
            return Err(ReportError::AssetPrecisionMismatch {
                journal_id: journal.id().clone(),
                line_id: posting.line_id().clone(),
                asset_id: posting.asset_id(),
                expected,
                actual,
            });
        }

        rows.push(JournalEntryRow {
            journal_id: journal.id().clone(),
            line_id: posting.line_id().clone(),
            posting_id: PostingId::new(journal.id(), posting.line_id()),
            timestamp: journal.timestamp(),
            account_id: posting.account_id(),
            account_label: account.label().to_owned(),
            instrument: posting.instrument(),
            instrument_label: metadata
                .instrument_label(&posting.instrument())
                .map(str::to_owned),
            connection_label: connection.label().to_owned(),
            network: connection.network().map(str::to_owned),
            connection_deleted: connection.is_deleted(),
            asset_id: posting.asset_id(),
            asset_code: asset.code().to_owned(),
            unit: asset.unit().to_owned(),
            side: posting.side(),
            amount: posting.amount(),
            role: posting.role(),
            annotation: Arc::clone(annotation),
        });
    }
    Ok(())
}

fn validate_unique_journal_ids<'a>(
    journals: impl Iterator<Item = &'a JournalGroup>,
) -> Result<(), ReportError> {
    let mut ids = journals.map(JournalGroup::id).collect::<Vec<_>>();
    ids.sort();
    for pair in ids.windows(2) {
        let [left, right] = pair else {
            continue;
        };
        if left == right {
            return Err(ReportError::DuplicateJournal {
                journal_id: clams_ledger::JournalId::clone(*left),
            });
        }
    }
    Ok(())
}


mod annotation;
pub use annotation::{AnnotatedJournal, JournalAnnotation, TAG_LIST_SEPARATOR};
mod rows;
pub use rows::{JournalAssetTotal, JournalEntriesReport, JournalEntryBatch, JournalEntryRow};
mod stream;
pub use stream::{JournalEntriesProjector, JournalEntriesStreamSummary, ReportStreamLimits};
mod errors;
pub use errors::ReportError;
