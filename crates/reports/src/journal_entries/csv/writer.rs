#![doc = " Bounded journal-entry CSV writer and accepted-view provenance records."]

use std::io::{self, Write};

use clams_ledger::{JournalId, LineId, Timestamp};

use super::super::JournalEntryBatch;
use super::encoding::{
    input_coverage_name, validate_csv_timestamp, validate_evidence_count, write_csv_row,
    write_non_posting_record,
};
use super::records::{report_json, retained_issue_json};
use super::{
    CSV_COLUMNS, CsvError, JournalCsvEvidenceSummary, JournalCsvProvenance, JournalEntriesReport,
};
use crate::{ReportCoverage, ReportStatus};

#[doc = " Incremental writer for whole-journal report batches."]
#[doc = ""]
#[doc = " Coverage is encoded before any posting and each whole batch is preflighted"]
#[doc = " before any of its rows are written. A later batch can still"]
#[doc = " fail, so callers must target a uniquely named unpublished temporary file"]
#[doc = " and make it visible only after [`Self::finish`] and durable-file validation."]
pub struct JournalEntriesCsvWriter<W: Write> {
    csv: csv::Writer<LimitedWriter<W>>,
    last_order: Option<(Timestamp, JournalId, LineId)>,
    status: &'static str,
    input_coverage: &'static str,
    expected_evidence: JournalCsvEvidenceSummary,
    issue_count: u64,
    postings_started: bool,
    provenance: Option<JournalCsvProvenance>,
}

struct LimitedWriter<W> {
    inner: W,
    maximum: u64,
    written: u64,
    exceeded: bool,
}

impl<W> LimitedWriter<W> {
    const fn new(inner: W, maximum: u64) -> Self {
        Self {
            inner,
            maximum,
            written: 0,
            exceeded: false,
        }
    }
}

impl<W: Write> Write for LimitedWriter<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let remaining = self.maximum.saturating_sub(self.written);
        if bytes.is_empty() {
            return Ok(0);
        }
        if remaining == 0 {
            self.exceeded = true;
            return Err(io::Error::new(
                io::ErrorKind::WriteZero,
                "journal-entry CSV output limit exceeded",
            ));
        }
        let allowed = usize::try_from(remaining)
            .unwrap_or(usize::MAX)
            .min(bytes.len());
        let bounded = bytes
            .get(..allowed)
            .ok_or_else(|| io::Error::other("CSV writer limit exceeded the supplied buffer"))?;
        let written = self.inner.write(bounded)?;
        let written_bytes = u64::try_from(written).or(Err(io::Error::other(
            "CSV writer byte count exceeds its u64 limit counter",
        )))?;
        self.written = self.written.saturating_add(written_bytes);
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

impl<W: Write> JournalEntriesCsvWriter<W> {
    #[doc = " Starts a CRLF journal-entry CSV with an explicit report metadata record."]
    #[doc = ""]
    #[doc = " # Errors"]
    #[doc = ""]
    #[doc = " Returns a JSON or CSV encode error if initial metadata cannot be encoded."]
    pub fn try_new(
        writer: W,
        coverage: &ReportCoverage,
        evidence: JournalCsvEvidenceSummary,
    ) -> Result<Self, CsvError> {
        Self::try_new_with_provenance(writer, coverage, evidence, None)
    }

    #[doc = " Starts a CSV with accepted-generation and root-snapshot provenance."]
    #[doc = ""]
    #[doc = " # Errors"]
    #[doc = " Returns a JSON or CSV encode error if initial metadata cannot be encoded."]
    pub fn try_new_with_provenance(
        writer: W,
        coverage: &ReportCoverage,
        evidence: JournalCsvEvidenceSummary,
        provenance: Option<JournalCsvProvenance>,
    ) -> Result<Self, CsvError> {
        Self::try_new_with_output_limit(writer, coverage, evidence, provenance, u64::MAX)
    }

    #[doc = " Starts an accepted-generation CSV and enforces an encoded output-byte limit."]
    #[doc = ""]
    #[doc = " The limit counts every byte emitted by the CSV encoder, including headers,"]
    #[doc = " escaped fields, provenance, evidence, CRLF terminators and the scan summary."]
    #[doc = " The supplied writer may receive a partial final record on rejection; durable"]
    #[doc = " callers must keep writing to an unpublished staging file until `finish` succeeds."]
    #[doc = ""]
    #[doc = " # Errors"]
    #[doc = ""]
    #[doc = " Returns an encode error when report metadata cannot be represented, or a CSV/write"]
    #[doc = " error when the header or initial report record cannot fit or cannot be written."]
    pub fn try_new_with_output_limit(
        writer: W,
        coverage: &ReportCoverage,
        evidence: JournalCsvEvidenceSummary,
        provenance: Option<JournalCsvProvenance>,
        maximum_bytes: u64,
    ) -> Result<Self, CsvError> {
        let report_evidence = report_json(coverage, evidence, provenance.as_ref())?;
        let status = if evidence.requires_incomplete_status() {
            ReportStatus::Incomplete
        } else {
            coverage.status()
        }
        .as_str();
        let input_coverage = input_coverage_name(coverage.input());
        let mut csv = csv::WriterBuilder::new()
            .terminator(csv::Terminator::CRLF)
            .from_writer(LimitedWriter::new(writer, maximum_bytes));
        if let Err(source) = csv.write_record(CSV_COLUMNS) {
            return Err(csv_output_error(
                &csv,
                CsvError::Encode {
                    message: source.to_string(),
                },
            ));
        }
        if let Err(error) =
            write_non_posting_record(&mut csv, "report", status, input_coverage, &report_evidence)
        {
            return Err(csv_output_error(&csv, error));
        }
        Ok(Self {
            csv,
            last_order: None,
            status,
            input_coverage,
            expected_evidence: evidence,
            issue_count: 0,
            postings_started: false,
            provenance,
        })
    }

    #[doc = " Writes one retained build issue before posting rows begin."]
    #[doc = ""]
    #[doc = " The caller must bound aggregate record count and identifier, kind, and"]
    #[doc = " payload bytes before calling this method. Arbitrary payload bytes are"]
    #[doc = " represented losslessly as a JSON byte array."]
    #[doc = ""]
    #[doc = " # Errors"]
    #[doc = ""]
    #[doc = " Returns an ordering, promised-count, JSON, CSV, or underlying write error."]
    pub fn write_issue(&mut self, id: &str, kind: &str, bytes: &[u8]) -> Result<(), CsvError> {
        if self.postings_started {
            return Err(CsvError::EvidenceAfterPosting);
        }
        let next = self.issue_count.saturating_add(1);
        if next > self.expected_evidence.retained_issue_count() {
            return Err(CsvError::EvidenceCountMismatch {
                kind: "issue",
                expected: self.expected_evidence.retained_issue_count(),
                actual: next,
            });
        }
        let evidence = retained_issue_json(id, kind, bytes)?;
        if let Err(error) = write_non_posting_record(
            &mut self.csv,
            "issue",
            self.status,
            self.input_coverage,
            &evidence,
        ) {
            return Err(self.output_error(error));
        }
        self.issue_count = next;
        Ok(())
    }

    #[doc = " Writes one fully projected journal batch."]
    #[doc = ""]
    #[doc = " # Errors"]
    #[doc = ""]
    #[doc = " Returns a timestamp, ordering, encoding, or underlying write error."]
    pub fn write_batch(&mut self, batch: &JournalEntryBatch) -> Result<(), CsvError> {
        let mut previous = self.last_order.clone();
        for row in batch.rows() {
            validate_csv_timestamp(row)?;
            let order = (
                row.timestamp(),
                row.journal_id().clone(),
                row.line_id().clone(),
            );
            if previous.as_ref().is_some_and(|last| order <= *last) {
                return Err(CsvError::OutOfOrder {
                    journal_id: row.journal_id().clone(),
                    line_id: row.line_id().clone(),
                    timestamp: row.timestamp(),
                });
            }
            previous = Some(order);
        }

        for row in batch.rows() {
            if let Err(error) = write_csv_row(&mut self.csv, row, self.status, self.input_coverage)
            {
                return Err(self.output_error(error));
            }
        }
        self.postings_started |= !batch.rows().is_empty();
        self.last_order = previous;
        Ok(())
    }

    pub(super) fn write_report_rows(
        &mut self,
        report: &JournalEntriesReport,
    ) -> Result<(), CsvError> {
        for row in report.rows() {
            if let Err(error) = write_csv_row(&mut self.csv, row, self.status, self.input_coverage)
            {
                return Err(self.output_error(error));
            }
        }
        self.postings_started = !report.rows().is_empty();
        Ok(())
    }

    #[doc = " Flushes the completed CSV stream."]
    #[doc = ""]
    #[doc = " # Errors"]
    #[doc = ""]
    #[doc = " Returns a promised evidence-count mismatch or the underlying flush failure."]
    pub fn finish(mut self) -> Result<(), CsvError> {
        self.flush()
    }

    #[doc = " Writes final range counts and flushes the completed CSV stream."]
    #[doc = ""]
    #[doc = " The summary follows all posting rows because the complete-range counts"]
    #[doc = " are known only after the selected journals have been scanned."]
    #[doc = ""]
    #[doc = " # Errors"]
    #[doc = " Returns an evidence-count mismatch, JSON/CSV encode error, or flush failure."]
    pub fn finish_with_scan_counts(
        mut self,
        scanned_journals: u64,
        selected_journals: u64,
        posting_rows: u64,
        excluded_journals: u64,
    ) -> Result<(), CsvError> {
        if self.provenance.is_none() {
            return Err(CsvError::MissingProvenance);
        }
        let evidence = serde_json::to_string(&ScanSummary {
            scanned_journals,
            selected_journals,
            posting_rows,
            excluded_journals,
        })
        .map_err(|error| CsvError::EvidenceEncode(error.to_string()))?;
        if let Err(error) = write_non_posting_record(
            &mut self.csv,
            "summary",
            self.status,
            self.input_coverage,
            &evidence,
        ) {
            return Err(self.output_error(error));
        }
        self.flush()
    }

    fn flush(&mut self) -> Result<(), CsvError> {
        validate_evidence_count(
            "issue",
            self.expected_evidence.retained_issue_count(),
            self.issue_count,
        )?;
        self.csv.flush().map_err(|source| {
            if self.csv.get_ref().exceeded {
                CsvError::OutputLimitExceeded {
                    maximum: self.csv.get_ref().maximum,
                }
            } else {
                CsvError::Flush { source }
            }
        })
    }

    fn output_error(&self, error: CsvError) -> CsvError {
        if self.csv.get_ref().exceeded {
            CsvError::OutputLimitExceeded {
                maximum: self.csv.get_ref().maximum,
            }
        } else {
            error
        }
    }
}

fn csv_output_error<W: Write>(csv: &csv::Writer<LimitedWriter<W>>, error: CsvError) -> CsvError {
    if csv.get_ref().exceeded {
        CsvError::OutputLimitExceeded {
            maximum: csv.get_ref().maximum,
        }
    } else {
        error
    }
}

#[derive(serde::Serialize)]
struct ScanSummary {
    scanned_journals: u64,
    selected_journals: u64,
    posting_rows: u64,
    excluded_journals: u64,
}
