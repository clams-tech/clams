#![doc = r" Capture configuration, records and the handle that submits them to the collector."]
use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::writer::{SystemIo, WriterIo};
use crate::{
    CaptureKind, MAX_SELECTED_ROOTS, Operation, Outcome, Provider, Reason, RunId, SafetyReason,
    SampleSource, Stage,
};

#[doc = r" An IO-free request for a bounded diagnostic collection."]
pub struct CaptureConfig {
    pub(crate) diagnostics_root: PathBuf,
    pub(crate) run_id: RunId,
    pub(crate) capture_kind: CaptureKind,
    pub(crate) selected_data_roots: Vec<PathBuf>,
    pub(crate) root_probe: fn(&std::path::Path) -> io::Result<bool>,
    pub(crate) invalid_reason: Option<Reason>,
    pub(crate) writer_io: Arc<dyn WriterIo>,
}

impl CaptureConfig {
    #[doc = r" Creates a capture request whose filesystem work runs on the writer thread."]
    pub fn new(
        diagnostics_root: PathBuf,
        run_id: RunId,
        capture_kind: CaptureKind,
        selected_data_roots: Vec<PathBuf>,
        root_probe: fn(&std::path::Path) -> io::Result<bool>,
    ) -> Self {
        Self::with_writer_io(
            diagnostics_root,
            run_id,
            capture_kind,
            selected_data_roots,
            root_probe,
            Arc::new(SystemIo),
        )
    }

    #[doc = r" Creates a capture request whose writer thread performs event I/O through `writer_io`."]
    pub(crate) fn with_writer_io(
        diagnostics_root: PathBuf,
        run_id: RunId,
        capture_kind: CaptureKind,
        selected_data_roots: Vec<PathBuf>,
        root_probe: fn(&std::path::Path) -> io::Result<bool>,
        writer_io: Arc<dyn WriterIo>,
    ) -> Self {
        let too_many_roots = selected_data_roots.len() > MAX_SELECTED_ROOTS;
        Self {
            diagnostics_root,
            run_id,
            capture_kind,
            selected_data_roots: if too_many_roots {
                Vec::new()
            } else {
                selected_data_roots
            },
            root_probe,
            invalid_reason: too_many_roots
                .then_some(Reason::Safety(SafetyReason::TooManySelectedRoots)),
            writer_io,
        }
    }
}

#[doc = r" A fixed-schema span completion or process resource sample."]
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "record", rename_all = "snake_case", deny_unknown_fields)]
pub enum Record {
    #[doc = r" A completed span with typed safe fields only."]
    SpanClosed {
        #[doc = r" Run-local span identity."]
        span_id: u64,
        #[doc = r" Optional run-local parent span identity."]
        parent_id: Option<u64>,
        #[doc = r" Allowlisted operation label."]
        operation: Operation,
        #[doc = r" Allowlisted stage label."]
        stage: Stage,
        #[doc = r" Bounded operation result classification."]
        outcome: Outcome,
        #[doc = r" Elapsed nanoseconds at span close."]
        end_elapsed_ns: u64,
        #[doc = r" Inclusive elapsed span duration in nanoseconds."]
        duration_ns: u64,
        #[doc = r" Optional bounded item count from an existing typed fact."]
        work_items: Option<u64>,
        #[doc = r" Optional retry attempt from an existing typed fact."]
        attempt: Option<u32>,
        #[doc = r" Optional statically allowlisted provider."]
        provider: Option<Provider>,
    },
    #[doc = r" One local process-resource sample."]
    ResourceSample {
        #[doc = r" Target child or sampling-wrapper role."]
        source: SampleSource,
        #[doc = r" Elapsed nanoseconds since the local run began."]
        elapsed_ns: u64,
        #[doc = r" Sampled process identifier, when known."]
        pid: Option<u32>,
        #[doc = r" Sampled process start time, when known."]
        process_start_time_secs: Option<u64>,
        #[doc = r" Finite nonnegative approximate CPU percentage, when available."]
        cpu_percent: Option<f32>,
        #[doc = r" Resident-memory sample in bytes, when available."]
        resident_bytes: Option<u64>,
    },
}

#[doc = r" The outcome of a bounded request to stop diagnostic collection."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FinishOutcome {
    #[doc = r" All accepted records and bounded artifacts were finalized successfully."]
    Complete,
    #[doc = r" Collection or finalization lost data or had a bounded failure."]
    Incomplete,
    #[doc = r" Capture was refused before a run artifact was admitted."]
    Refused(Reason),
    #[doc = r" Capture artifacts could not be read or written safely."]
    Unavailable(Reason),
    #[doc = r" The caller's two-second wait expired; later disk I/O may remain blocked."]
    TimedOut,
    #[doc = r" Complete publication was authorized before the wait expired and is finishing."]
    #[doc = r" Inspect the run status to learn whether its atomic manifest publication completed."]
    PublicationPending,
}

const _: () = assert!(
    std::mem::size_of::<Record>() <= 512,
    "diagnostic records must stay within the fixed 512-byte queue bound"
);
