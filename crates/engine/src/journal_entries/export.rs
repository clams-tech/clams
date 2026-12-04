#![doc = "Writes the accepted generation as a bounded, provenance-bearing CSV."]

use std::{fs::File, path::Path};

use clams_reports::journal_entries::{
    JournalCsvProvenance, JournalEntriesCsvWriter, JournalEntriesProjector,
};
use clams_storage_sqlite::api::journal::JournalPageQuery;

use crate::{
    CancellationToken, EngineRead, JournalCsvReceipt, JournalEntriesCsvReceipt,
    JournalEntriesCsvRequest, JournalEntriesReadError, projection::file_publish,
};

impl EngineRead<'_> {
    #[doc = " Writes the accepted generation as a bounded, provenance-bearing CSV."]
    #[doc = ""]
    #[doc = " The selected generation, catalogue labels, effective account overrides,"]
    #[doc = " exclusions, retained evidence and root revision all come from this read"]
    #[doc = " snapshot. The destination changes by same-directory atomic replacement."]
    #[doc = " Existing destinations are preserved using a same-directory hard link,"]
    #[doc = " which requires exclusive destination ownership for this operation and no"]
    #[doc = " in-place mutation by another writer. Filesystems without hard-link support"]
    #[doc = " reject replacement while the existing destination remains untouched."]
    #[doc = ""]
    #[doc = " # Errors"]
    #[doc = " Returns selection, evidence, journal, report, cancellation, limit, CSV,"]
    #[doc = " staging, or durable replacement errors. Failures before rename leave the old"]
    #[doc = " destination intact. A parent-directory sync failure after rename reports that"]
    #[doc = " the new destination is visible while durability is unconfirmed, and identifies"]
    #[doc = " the preserved previous file when there was one."]
    pub fn write_journal_entries_csv(
        &self,
        request: &JournalEntriesCsvRequest,
        cancellation: &CancellationToken,
    ) -> Result<JournalEntriesCsvReceipt, JournalEntriesReadError> {
        self.write_journal_entries_csv_selected(request, &JournalPageQuery::default(), cancellation)
    }

    #[doc = " Writes the CSV of [`Self::write_journal_entries_csv`] restricted to the whole journals"]
    #[doc = " that `selection` selects, as [`Self::journal_entries_selected`] does."]
    #[doc = ""]
    #[doc = " Each posting row of a selected journal carries its tags and note in the `tags` and"]
    #[doc = " `note` columns. Unselected journals are scanned but neither written nor counted as"]
    #[doc = " excluded; the summary record's `scanned_journals` includes them."]
    #[doc = ""]
    #[doc = " # Errors"]
    #[doc = " Returns the errors of [`Self::write_journal_entries_csv`]."]
    pub fn write_journal_entries_csv_selected(
        &self,
        request: &JournalEntriesCsvRequest,
        selection: &JournalPageQuery,
        cancellation: &CancellationToken,
    ) -> Result<JournalEntriesCsvReceipt, JournalEntriesReadError> {
        let destination = crate::paths::validate_output_destination(
            self.engine().root_path(),
            &request.destination,
        )
        .map_err(|source| JournalEntriesReadError::Io {
            action: "validate CSV destination",
            path: request.destination.clone(),
            source,
        })?;
        let context = super::prepare(self, cancellation)?;
        let staging = file_publish::staging_path(&destination, request.operation_id)?;
        if cancellation.is_cancelled() {
            return Err(JournalEntriesReadError::Cancelled);
        }
        let file = file_publish::create_staging_file(&staging)?;
        match write_staged(
            self,
            request,
            selection,
            &context,
            &StagedPaths {
                destination: &destination,
                staging: &staging,
            },
            cancellation,
            file,
        ) {
            Ok(receipt) => Ok(receipt),
            Err(error) => {
                if let Err(source) = file_publish::cleanup_failed_staging(&staging, &error) {
                    return Err(JournalEntriesReadError::Io {
                        action: "clean failed CSV staging file",
                        path: staging,
                        source,
                    });
                }
                Err(error)
            }
        }
    }
}

struct StagedPaths<'a> {
    destination: &'a Path,
    staging: &'a Path,
}

fn sync_staged_file(file: &File, staging: &Path) -> Result<u64, JournalEntriesReadError> {
    file.sync_all()
        .map_err(|source| JournalEntriesReadError::Io {
            action: "sync CSV staging file",
            path: staging.to_path_buf(),
            source,
        })?;
    let metadata = file
        .metadata()
        .map_err(|source| JournalEntriesReadError::Io {
            action: "inspect CSV staging file",
            path: staging.to_path_buf(),
            source,
        })?;
    Ok(metadata.len())
}

fn write_staged(
    read: &EngineRead<'_>,
    request: &JournalEntriesCsvRequest,
    selection: &JournalPageQuery,
    context: &super::JournalEntriesContext,
    paths: &StagedPaths<'_>,
    cancellation: &CancellationToken,
    mut file: File,
) -> Result<JournalEntriesCsvReceipt, JournalEntriesReadError> {
    if cancellation.is_cancelled() {
        return Err(JournalEntriesReadError::Cancelled);
    }
    let evidence_summary = context.evidence.summary;
    let provenance = JournalCsvProvenance {
        generation_id: context.generation.generation.0.to_string(),
        root_revision: context.root_revision.0,
        from: request
            .report
            .range
            .start()
            .map(clams_ledger::Timestamp::to_rfc3339),
        to: request
            .report
            .range
            .end()
            .map(clams_ledger::Timestamp::to_rfc3339),
    };
    let mut csv = JournalEntriesCsvWriter::try_new_with_output_limit(
        &mut file,
        &context.coverage,
        evidence_summary,
        Some(provenance),
        request.max_csv_bytes,
    )?;
    for issue in &context.evidence.issues {
        csv.write_issue(&issue.id, &issue.kind, &issue.bytes)?;
    }
    let mut projector = JournalEntriesProjector::new(
        request.report.range,
        context.coverage.clone(),
        request.report.limits,
    );
    let scan = super::visit_effective_journals(
        read,
        &request.report,
        selection,
        cancellation,
        |journal, annotation| {
            if let Some(batch) =
                projector.project_annotated(journal, &context.metadata, annotation)?
            {
                csv.write_batch(&batch)?;
            }
            Ok(())
        },
    )?;
    let summary = projector.finish()?;
    csv.finish_with_scan_counts(
        scan.scanned,
        summary.journal_count(),
        summary.row_count(),
        scan.excluded,
    )?;
    let file_bytes = sync_staged_file(&file, paths.staging)?;
    drop(file);
    let preserved_previous = file_publish::publish_file(
        paths.staging,
        paths.destination,
        request.operation_id,
        &read.engine().seams.fs,
    )?;
    let csv = JournalCsvReceipt {
        destination: paths.destination.to_path_buf(),
        preserved_previous,
        report_status: context.coverage.status(),
        input_coverage: context.coverage.input(),
        journal_count: summary.journal_count(),
        row_count: summary.row_count(),
        issue_count: evidence_summary.retained_issue_count(),
        issue_evidence_complete: evidence_summary.evidence_complete(),
        file_bytes,
    };
    Ok(JournalEntriesCsvReceipt {
        csv,
        generation: context.generation.generation,
        root_revision: context.root_revision,
        published: context.generation.clone(),
        coverage: context.coverage.clone(),
        scanned_journals: scan.scanned,
        excluded_journals: scan.excluded,
    })
}
