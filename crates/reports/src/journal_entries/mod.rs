#![doc = r" Journal-entry projection and general CSV encoding."]
#![doc = r""]
#![doc = r" This report selects whole ledger journals with its own [`ReportRange`] and"]
#![doc = r" produces [`JournalEntriesReport`] rows. Shared display metadata and input"]
#![doc = r" coverage come from the crate root. Other named reports can define their own"]
#![doc = r" input history, selection semantics, calculations, and result types alongside"]
#![doc = r" this module."]
#![doc = r""]
#![doc = r" [`build_journal_entries_report`] is a pure projection; the separate"]
#![doc = r" [`write_journal_entries_csv`] encoder writes only to a caller-supplied writer."]

mod csv;
mod report;

pub use csv::{
    CSV_COLUMNS, CsvError, JournalCsvEvidenceSummary, JournalCsvProvenance,
    JournalEntriesCsvWriter, write_journal_entries_csv,
};
pub use report::{
    AnnotatedJournal, JournalAnnotation, JournalAssetTotal, JournalEntriesProjector,
    JournalEntriesReport, JournalEntriesStreamSummary, JournalEntryBatch, JournalEntryRow,
    ReportError, ReportRange, ReportStreamLimits, TAG_LIST_SEPARATOR,
    build_annotated_journal_entries_report, build_journal_entries_report,
};
