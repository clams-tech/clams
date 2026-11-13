#![doc = "Prepares the engine context and read limits for journal entries reports."]

use clams_ledger::Revision;
use clams_reports::{InputCoverage, ReportCoverage, ReportMetadata};
use clams_storage_sqlite::api::PublishedGeneration;
use clams_storage_sqlite::api::journal::JournalReadLimits;

use crate::{CancellationToken, EngineRead, JournalEntriesReadError, projection::csv_evidence};

use crate::projection::csv_evidence::CsvEvidence;

pub(crate) struct JournalEntriesContext {
    pub generation: PublishedGeneration,
    pub root_revision: Revision,
    pub metadata: ReportMetadata,
    pub coverage: ReportCoverage,
    pub evidence: CsvEvidence,
}

pub(crate) fn prepare(
    read: &EngineRead<'_>,
    cancellation: &CancellationToken,
) -> Result<JournalEntriesContext, JournalEntriesReadError> {
    check_cancelled(cancellation)?;
    let generation = crate::Engine::select_active_generation_from_read(read.view(), cancellation)?;
    let root_revision = read.root_info()?.data_revision;
    let evidence = csv_evidence::load(read, generation.issue_count, cancellation)?;
    let base = ReportCoverage::new(InputCoverage::Complete, Vec::new());
    let coverage =
        crate::projection::effective_artifact_report_coverage(&generation, &base, evidence.summary);
    let reader = crate::EngineJournalRead::open(read, metadata_read_limits())?;
    let metadata = reader.report_metadata()?;
    check_cancelled(cancellation)?;
    Ok(JournalEntriesContext {
        generation,
        root_revision,
        metadata,
        coverage,
        evidence,
    })
}

pub(super) fn read_limits(
    max_journals: u64,
    max_rows: u64,
    max_postings_per_journal: usize,
) -> JournalReadLimits {
    JournalReadLimits {
        max_journals: max_journals
            .min(clams_storage_sqlite::api::journal::MAX_JOURNAL_READ_JOURNALS),
        max_rows: max_rows
            .max(u64::try_from(max_postings_per_journal).unwrap_or(u64::MAX))
            .min(clams_storage_sqlite::api::journal::MAX_JOURNAL_READ_ROWS),
    }
}

const fn metadata_read_limits() -> JournalReadLimits {
    JournalReadLimits {
        max_journals: clams_storage_sqlite::api::journal::MAX_JOURNAL_READ_JOURNALS,
        max_rows: clams_storage_sqlite::api::journal::MAX_JOURNAL_READ_ROWS,
    }
}

pub(super) fn check_cancelled(
    cancellation: &CancellationToken,
) -> Result<(), JournalEntriesReadError> {
    if cancellation.is_cancelled() {
        Err(JournalEntriesReadError::Cancelled)
    } else {
        Ok(())
    }
}
