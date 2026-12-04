#![doc = "Journal entries request, limits and receipts for bounded selection and projection of one accepted generation, as rows or CSV."]

use std::path::PathBuf;

use crate::{JournalCsvReceipt, JournalReadError, ProjectionError};
use clams_ledger::{Generation, Revision};
use clams_reports::{ReportCoverage, journal_entries::ReportRange};
use clams_storage_sqlite::api::JournalIssue;
use thiserror::Error;

#[doc = " Bounded selection and projection limits for one accepted-generation report."]
#[non_exhaustive]
#[derive(Debug, Clone)]
pub struct JournalEntriesRequest {
    #[doc = " Inclusive lower and exclusive upper UTC timestamp bounds."]
    pub range: ReportRange,
    #[doc = " Whole-journal, posting-row, and per-journal posting bounds."]
    pub limits: clams_reports::journal_entries::ReportStreamLimits,
    #[doc = " Maximum logical bytes retained for cloned whole journals and projected rows."]
    #[doc = ""]
    #[doc = " This is enforced by [`EngineRead::journal_entries`](crate::EngineRead::journal_entries)"]
    #[doc = " before the report is returned. The accounting includes journal and row structs,"]
    #[doc = " owned text and report-order references. Zero is invalid for a materialized read. The CSV"]
    #[doc = " writer streams pages and does not use this cap."]
    pub max_materialized_bytes: u64,
}

impl JournalEntriesRequest {
    #[doc = "Creates a journal-entries report request."]
    #[must_use]
    pub const fn new(
        range: ReportRange,
        limits: clams_reports::journal_entries::ReportStreamLimits,
        max_materialized_bytes: u64,
    ) -> Self {
        Self {
            range,
            limits,
            max_materialized_bytes,
        }
    }
}

#[doc = " Completed report from one accepted generation and one committed root view."]
#[non_exhaustive]
#[derive(Debug)]
pub struct JournalEntriesReceipt {
    #[doc = " Exact posting rows with catalogue labels and the effective coverage status."]
    pub report: clams_reports::journal_entries::JournalEntriesReport,
    #[doc = " Accepted immutable generation selected in this read snapshot."]
    pub generation: Generation,
    #[doc = " Root data revision binding account overrides and exclusions."]
    pub root_revision: Revision,
    #[doc = " Publication versions, coverage and declared counts of the selected generation."]
    pub published: clams_storage_sqlite::api::PublishedGeneration,
    #[doc = " Effective source/report coverage after artifact and retained evidence checks."]
    pub coverage: ReportCoverage,
    #[doc = " All retained issues, bounded and read from the same snapshot."]
    pub issues: Vec<JournalIssue>,
    #[doc = " Whether retained evidence counts match the publication's declared counts."]
    pub issue_evidence_complete: bool,
    #[doc = " Whole journals visited in the requested range, including exclusions."]
    pub scanned_journals: u64,
    #[doc = " Whole journals excluded by current account overrides in the requested range."]
    pub excluded_journals: u64,
}

#[doc = " Destination and operation identity for a durable report CSV."]
#[non_exhaustive]
#[derive(Debug, Clone)]
pub struct JournalEntriesCsvRequest {
    #[doc = " Report range, catalogue authority, and resource limits."]
    pub report: JournalEntriesRequest,
    #[doc = " Final CSV destination. An existing file remains available during replacement."]
    pub destination: PathBuf,
    #[doc = " Caller-generated identity for staging and preserved-previous names."]
    pub operation_id: uuid::Uuid,
    #[doc = " Maximum encoded CSV bytes, separate from input-artifact and read-page bounds."]
    #[doc = " The writer enforces this before publishing the staging file."]
    pub max_csv_bytes: u64,
}

impl JournalEntriesCsvRequest {
    #[doc = "Creates a journal-entries CSV publication request."]
    #[must_use]
    pub const fn new(
        report: JournalEntriesRequest,
        destination: PathBuf,
        operation_id: uuid::Uuid,
        max_csv_bytes: u64,
    ) -> Self {
        Self {
            report,
            destination,
            operation_id,
            max_csv_bytes,
        }
    }
}

#[doc = " Completed CSV publication with the provenance used to construct it."]
#[non_exhaustive]
#[derive(Debug, Clone)]
pub struct JournalEntriesCsvReceipt {
    #[doc = " Durable file publication result and byte/count summary."]
    pub csv: JournalCsvReceipt,
    #[doc = " Accepted immutable generation selected in the same read snapshot."]
    pub generation: Generation,
    #[doc = " Root revision binding account overrides and exclusions."]
    pub root_revision: Revision,
    #[doc = " Publication versions, coverage and declared counts of the selected generation."]
    pub published: clams_storage_sqlite::api::PublishedGeneration,
    #[doc = " Effective coverage encoded in the CSV report record."]
    pub coverage: ReportCoverage,
    #[doc = " Whole journals visited in the requested range, including exclusions."]
    pub scanned_journals: u64,
    #[doc = " Whole journals excluded by current account overrides in the requested range."]
    pub excluded_journals: u64,
}

#[doc = " Failure returns no partial report and leaves the accepted root unchanged."]
#[non_exhaustive]
#[derive(Debug, Error)]
pub enum JournalEntriesReadError {
    #[doc = " Cancellation requested between bounded units of work."]
    #[error("journal entries report cancelled")]
    Cancelled,
    #[doc = " A caller-owned work or output bound was exhausted."]
    #[error("journal entries {resource} limit exceeded ({limit})")]
    Limit {
        #[doc = " Exhausted resource."]
        resource: &'static str,
        #[doc = " Inclusive configured maximum."]
        limit: u64,
    },
    #[doc = " Active publication selection or destination policy failed."]
    #[error(transparent)]
    Projection(#[from] ProjectionError),
    #[doc = " Journal decoding, metadata, or query failed."]
    #[error(transparent)]
    Read(#[from] JournalReadError),
    #[doc = " Root snapshot or effective override read failed."]
    #[error(transparent)]
    Storage(#[from] clams_storage_sqlite::api::StorageError),
    #[doc = " Exact row projection or stream validation failed."]
    #[error(transparent)]
    Report(#[from] clams_reports::journal_entries::ReportError),
    #[doc = " CSV record encoding or durable stream flush failed."]
    #[error(transparent)]
    Csv(#[from] clams_reports::journal_entries::CsvError),
    #[doc = " Staging or durable publication failed."]
    #[error("could not {action} `{path}`")]
    Io {
        #[doc = " Filesystem operation which failed."]
        action: &'static str,
        #[doc = " Path involved in the operation."]
        path: PathBuf,
        #[doc = " Underlying error."]
        #[source]
        source: std::io::Error,
    },
}
