#![doc = r" Input and output bounds the CLI passes to the journal and report engines."]

#[doc = r" Most journals a CLI replay, report or export streams."]
pub(crate) const MAX_JOURNALS: u64 = 100_000_000;

#[doc = r" Most rows a CLI report or export emits."]
pub(crate) const MAX_ROWS: u64 = 400_000_000;

#[doc = "Largest in-memory PDF or buffered report file the CLI writes."]
pub(crate) const MAX_REPORT_FILE_BYTES: u64 = 512 * 1024 * 1024;

#[doc = "Unbounded byte cap for streaming CSV exports written directly to disk."]
pub(crate) const MAX_STREAMING_CSV_BYTES: u64 = u64::MAX;

#[doc = r" Most postings one journal may carry through the CLI's streams."]
pub(crate) const MAX_POSTINGS_PER_JOURNAL: usize = 4096;
