#![doc = r" Event writer that appends records within byte bounds and finalizes the artifact."]
use std::fs::File;
use std::io::Write;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;

use crate::collector::Shared;
use crate::failure::Failure;
use crate::manifest::{
    EVENTS_NAME, MAX_MANIFEST_BYTES, MAX_REASON_ROWS, MAX_RUN_BYTES, MAX_SUMMARY_BYTES, Manifest,
    SUMMARY_NAME, SUMMARY_TEMP,
};
use crate::paths::validate_root;
use crate::summary::CaptureSummary;
use crate::{
    CaptureConfig, CaptureKind, CaptureState, CollectionReason, FinishOutcome, ProcessReason,
    Reason, Record, RetentionReason,
};
use fs4::FileExt;

pub(crate) mod finalization;
mod io_seam;
mod storage;
pub(crate) use io_seam::{SystemIo, WriterIo};
use storage::{
    admit, capped_reasons, create_diagnostics_root, create_private_file, finalize_without_events,
    record_refusal, refused, unavailable, write_atomic_bytes, write_manifest,
};

const MAX_LINE_BYTES: usize = 16 * 1024;
const EVENT_RESERVE_BYTES: u64 = MAX_RUN_BYTES
    .saturating_sub(MAX_SUMMARY_BYTES)
    .saturating_sub(MAX_MANIFEST_BYTES.saturating_mul(2));
const RECEIVE_POLL: Duration = Duration::from_millis(20);

struct PreparedCapture {
    root: std::path::PathBuf,
    run_dir: std::path::PathBuf,
    manifest: Manifest,
    events: File,
    writer_io: Arc<dyn WriterIo>,
}

impl PreparedCapture {
    fn reached(&self, stage: finalization::FinalizationStage) {
        self.writer_io
            .finalization_stage(stage, &self.manifest.run_id);
    }
}

pub(crate) fn run(
    config: &CaptureConfig,
    receiver: Receiver<Record>,
    shared: &Shared,
) -> FinishOutcome {
    let mut capture = match prepare_capture(config, shared) {
        Ok(capture) => capture,
        Err(outcome) => return outcome,
    };
    let run_id = capture.manifest.run_id.clone();
    let (summary, event_budget_bytes, event_bytes) = drain_records(
        &receiver,
        &mut capture.events,
        config.capture_kind,
        (&run_id, capture.writer_io.as_ref()),
        shared,
    );
    drop(receiver);
    finalize_capture(
        &mut capture,
        &summary,
        event_budget_bytes,
        event_bytes,
        shared,
    )
}

fn prepare_capture(
    config: &CaptureConfig,
    shared: &Shared,
) -> Result<PreparedCapture, FinishOutcome> {
    if let Some(reason) = config.invalid_reason {
        return Err(FinishOutcome::Refused(reason));
    }
    let root = validate_root(
        &config.diagnostics_root,
        &config.selected_data_roots,
        config.root_probe,
    )
    .map_err(|failure| refused(&failure))?;
    if create_diagnostics_root(&root).is_err() {
        return Err(FinishOutcome::Unavailable(Reason::Process(
            ProcessReason::WriterFailed,
        )));
    }
    let root = validate_root(&root, &config.selected_data_roots, config.root_probe)
        .map_err(|failure| refused(&failure))?;
    let run_dir = root.join(config.run_id.as_str());
    let lock = match admit(&root, &run_dir, &config.run_id) {
        Ok(lock) => lock,
        Err(FinishOutcome::Refused(reason)) => {
            if reason == Reason::Retention(RetentionReason::RetentionLimitReached) {
                let _refusal_status = record_refusal(
                    &root,
                    &config.run_id,
                    config.capture_kind,
                    &config.selected_data_roots,
                    config.root_probe,
                    reason,
                );
            }
            return Err(FinishOutcome::Refused(reason));
        }
        Err(outcome) => return Err(outcome),
    };
    let mut manifest = Manifest::collecting(config.run_id.clone(), config.capture_kind);
    manifest.state = CaptureState::Incomplete;
    if write_manifest(&run_dir, &manifest, false).is_err() {
        drop(FileExt::unlock(&lock));
        return Err(FinishOutcome::Unavailable(Reason::Process(
            ProcessReason::WriteFailed,
        )));
    }
    let events = match create_private_file(&run_dir.join(EVENTS_NAME)) {
        Ok(events) => events,
        Err(error) => {
            let failure = Failure::caused(Reason::Process(ProcessReason::WriteFailed), error);
            shared.mark_incomplete(failure.reason());
            let _incomplete_status = finalize_without_events(&run_dir, &mut manifest, shared);
            drop(FileExt::unlock(&lock));
            return Err(unavailable(&failure));
        }
    };
    drop(FileExt::unlock(&lock));
    Ok(PreparedCapture {
        root,
        run_dir,
        manifest,
        events,
        writer_io: Arc::clone(&config.writer_io),
    })
}

fn drain_records(
    receiver: &Receiver<Record>,
    events: &mut File,
    capture_kind: CaptureKind,
    (run_id, writer_io): (&crate::RunId, &dyn WriterIo),
    shared: &Shared,
) -> (CaptureSummary, u64, u64) {
    let mut summary = CaptureSummary::new(capture_kind);
    let mut event_budget_bytes = 0_u64;
    let mut accepting_events = true;
    let mut stopped_reason = None;
    loop {
        match receiver.recv_timeout(RECEIVE_POLL) {
            Ok(record) => {
                process_if_accepting(
                    events,
                    &mut event_budget_bytes,
                    &mut summary,
                    &record,
                    shared,
                    &mut accepting_events,
                    &mut stopped_reason,
                );
            }
            Err(RecvTimeoutError::Timeout) => {
                if shared
                    .finish_requested
                    .load(std::sync::atomic::Ordering::Acquire)
                    && shared.in_flight.load(std::sync::atomic::Ordering::Acquire) == 0
                {
                    while let Ok(record) = receiver.try_recv() {
                        process_if_accepting(
                            events,
                            &mut event_budget_bytes,
                            &mut summary,
                            &record,
                            shared,
                            &mut accepting_events,
                            &mut stopped_reason,
                        );
                    }
                    break;
                }
            }
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    let flush_failed = writer_io.flush_events(events).is_err();
    let sync_failed = writer_io.sync_events(events).is_err();
    if flush_failed || sync_failed {
        shared.mark_incomplete(Reason::Process(ProcessReason::FlushFailed));
    }
    writer_io.finalization_stage(finalization::FinalizationStage::EventsSynced, run_id);
    if shared.is_timed_out() {
        shared.mark_incomplete(Reason::Process(ProcessReason::ShutdownTimedOut));
    }
    let event_bytes = match events.metadata() {
        Ok(metadata) => metadata.len(),
        Err(error) => {
            let failure = Failure::caused(Reason::Process(ProcessReason::WriteFailed), error);
            shared.mark_incomplete(failure.reason());
            event_budget_bytes
        }
    };
    (summary, event_budget_bytes, event_bytes)
}

fn finalize_capture(
    capture: &mut PreparedCapture,
    summary: &CaptureSummary,
    event_budget_bytes: u64,
    event_bytes: u64,
    shared: &Shared,
) -> FinishOutcome {
    let (artifact_bytes, summary_written) =
        write_summary(capture, summary, event_budget_bytes, event_bytes, shared);
    if summary_written {
        capture.reached(finalization::FinalizationStage::SummarySynced);
    }
    let reasons = final_reasons(shared);
    let timed_out = shared.is_timed_out();
    let complete = reasons.is_empty() && summary_written && !timed_out;
    capture.manifest.state = if complete {
        CaptureState::Complete
    } else {
        CaptureState::Incomplete
    };
    capture.manifest.reasons = reasons;
    capture.manifest.dropped_records = shared.dropped_records();
    capture.manifest.reserved_bytes = if complete { 0 } else { MAX_RUN_BYTES };
    capture.manifest.artifact_bytes = artifact_bytes;
    if timed_out {
        capture.manifest.reasons = capped_reasons(shared.reasons());
    }
    finalization::persist_final_manifest(capture, complete, shared)
}

fn write_summary(
    capture: &PreparedCapture,
    summary: &CaptureSummary,
    event_budget_bytes: u64,
    actual_event_bytes: u64,
    shared: &Shared,
) -> (u64, bool) {
    let summary_bytes = match serde_json::to_vec(&summary) {
        Ok(bytes) if bytes.len() <= usize::try_from(MAX_SUMMARY_BYTES).unwrap_or(usize::MAX) => {
            bytes
        }
        _ => {
            shared.mark_incomplete(Reason::Collection(CollectionReason::SummaryLimitReached));
            Vec::new()
        }
    };
    let summary_written = !summary_bytes.is_empty()
        && event_budget_bytes
            .checked_add(u64::try_from(summary_bytes.len()).unwrap_or(u64::MAX))
            .is_some_and(|size| {
                size <= MAX_RUN_BYTES.saturating_sub(MAX_MANIFEST_BYTES.saturating_mul(2))
            })
        && write_atomic_bytes(&capture.run_dir, SUMMARY_TEMP, SUMMARY_NAME, &summary_bytes).is_ok();
    if !summary_written {
        shared.mark_incomplete(Reason::Process(ProcessReason::WriteFailed));
    }
    if shared.is_timed_out() {
        shared.mark_incomplete(Reason::Process(ProcessReason::ShutdownTimedOut));
    }
    let artifact_bytes = actual_event_bytes.saturating_add(if summary_written {
        u64::try_from(summary_bytes.len()).unwrap_or(u64::MAX)
    } else {
        0
    });
    let reserved_bytes = event_budget_bytes.saturating_add(if summary_written {
        u64::try_from(summary_bytes.len()).unwrap_or(u64::MAX)
    } else {
        0
    });
    if reserved_bytes > MAX_RUN_BYTES.saturating_sub(MAX_MANIFEST_BYTES.saturating_mul(2)) {
        shared.mark_incomplete(Reason::Retention(RetentionReason::ArtifactLimitReached));
    }
    (artifact_bytes, summary_written)
}

fn final_reasons(shared: &Shared) -> Vec<Reason> {
    let mut reasons = shared.reasons();
    if reasons.len() > MAX_REASON_ROWS {
        shared.mark_incomplete(Reason::Collection(CollectionReason::ReasonLimitReached));
        reasons = capped_reasons(shared.reasons());
    }
    capped_reasons(reasons)
}

fn process_record(
    events: &mut impl Write,
    event_budget_bytes: &mut u64,
    summary: &mut CaptureSummary,
    record: &Record,
    shared: &Shared,
) -> bool {
    let mut line = match serde_json::to_vec(record) {
        Ok(line) if line.len() <= MAX_LINE_BYTES => line,
        _ => {
            shared.mark_incomplete(Reason::Collection(CollectionReason::RecordTooLarge));
            shared.record_dropped();
            return true;
        }
    };
    line.push(b'\n');
    let next_bytes =
        match event_budget_bytes.checked_add(u64::try_from(line.len()).unwrap_or(u64::MAX)) {
            Some(next) if next <= EVENT_RESERVE_BYTES => next,
            _ => {
                shared.mark_incomplete(Reason::Retention(RetentionReason::ArtifactLimitReached));
                shared.record_dropped();
                return true;
            }
        };
    *event_budget_bytes = next_bytes;
    if events.write_all(&line).is_err() {
        shared.mark_incomplete(Reason::Process(ProcessReason::WriteFailed));
        shared.record_dropped();
        return false;
    }
    if let Err(reason) = summary.add_record(record) {
        shared.mark_incomplete(reason);
    }
    true
}

fn process_if_accepting(
    events: &mut impl Write,
    event_budget_bytes: &mut u64,
    summary: &mut CaptureSummary,
    record: &Record,
    shared: &Shared,
    accepting_events: &mut bool,
    stopped_reason: &mut Option<Reason>,
) {
    if *accepting_events {
        if !process_record(events, event_budget_bytes, summary, record, shared) {
            *accepting_events = false;
            *stopped_reason = Some(Reason::Process(ProcessReason::WriteFailed));
        }
    } else {
        shared.record_dropped();
        if let Some(reason) = stopped_reason {
            shared.mark_incomplete(*reason);
        }
    }
}

