#![doc = r" Final manifest persistence and the stages of publishing a capture."]
use fs4::FileExt;

use super::PreparedCapture;
use super::storage::{
    acquire_lock, publish_manifest_temporary, replace_manifest_temporary, write_manifest_temporary,
};
use crate::collector::Shared;
use crate::failure::Failure;
use crate::manifest::MAX_RUN_BYTES;
use crate::{CaptureState, FinishOutcome, ProcessReason, Reason, RetentionReason};

pub(super) fn persist_final_manifest(
    capture: &mut PreparedCapture,
    complete: bool,
    shared: &Shared,
) -> FinishOutcome {
    let lock = match acquire_lock(&capture.root) {
        Ok(lock) => lock,
        Err(error) => {
            let failure = Failure::caused(Reason::Retention(RetentionReason::RetentionBusy), error);
            shared.mark_incomplete(failure.reason());
            capture.manifest.reserved_bytes = MAX_RUN_BYTES;
            publish_incomplete(capture, shared);
            return FinishOutcome::Incomplete;
        }
    };
    let outcome = if complete && !shared.is_timed_out() {
        publish_complete(capture, shared)
    } else {
        if shared.is_timed_out() {
            shared.mark_incomplete(Reason::Process(ProcessReason::ShutdownTimedOut));
        }
        capture.manifest.reserved_bytes = 0;
        publish_incomplete(capture, shared);
        FinishOutcome::Incomplete
    };
    drop(FileExt::unlock(&lock));
    outcome
}

fn publish_complete(capture: &mut PreparedCapture, shared: &Shared) -> FinishOutcome {
    capture.manifest.state = CaptureState::Complete;
    capture.manifest.reasons.clear();
    capture.manifest.dropped_records = 0;
    capture.manifest.reserved_bytes = 0;
    if stage_manifest(capture).is_err() {
        shared.mark_incomplete(Reason::Process(ProcessReason::WriteFailed));
        publish_incomplete(capture, shared);
        return FinishOutcome::Incomplete;
    }
    capture.reached(FinalizationStage::PreparedManifestSynced);
    if !shared.authorize_publication() {
        shared.mark_incomplete(Reason::Process(ProcessReason::ShutdownTimedOut));
        capture.manifest.state = CaptureState::Incomplete;
        capture.manifest.reserved_bytes = 0;
        capture.manifest.reasons = crate::writer::capped_reasons(shared.reasons());
        let _incomplete_publication = replace_staged_manifest(capture);
        return FinishOutcome::Incomplete;
    }
    capture.reached(FinalizationStage::CommitAuthorized);
    match publish_manifest_temporary(&capture.run_dir) {
        Ok(()) => {
            capture.reached(FinalizationStage::ManifestRenamed);
            shared.mark_published();
            capture.reached(FinalizationStage::Published);
            FinishOutcome::Complete
        }
        Err(error) => {
            let failure = Failure::caused(Reason::Process(ProcessReason::WriteFailed), error);
            shared.mark_publication_failed();
            shared.mark_incomplete(failure.reason());
            FinishOutcome::Incomplete
        }
    }
}

fn publish_incomplete(capture: &mut PreparedCapture, shared: &Shared) {
    capture.manifest.state = CaptureState::Incomplete;
    capture.manifest.reasons = crate::writer::capped_reasons(shared.reasons());
    capture.manifest.dropped_records = shared.dropped_records();
    if capture.manifest.reasons.is_empty() {
        capture
            .manifest
            .reasons
            .push(Reason::Process(ProcessReason::WriterFailed));
    }
    let _publication_result = replace_staged_manifest(capture);
}

fn stage_manifest(capture: &PreparedCapture) -> std::io::Result<()> {
    write_manifest_temporary(&capture.run_dir, &capture.manifest)
}

fn replace_staged_manifest(capture: &PreparedCapture) -> std::io::Result<()> {
    match replace_manifest_temporary(&capture.run_dir, &capture.manifest) {
        Ok(()) => publish_manifest_temporary(&capture.run_dir),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            write_manifest_temporary(&capture.run_dir, &capture.manifest)?;
            publish_manifest_temporary(&capture.run_dir)
        }
        Err(error) => Err(error),
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum FinalizationStage {
    EventsSynced,
    SummarySynced,
    PreparedManifestSynced,
    CommitAuthorized,
    ManifestRenamed,
    Published,
}
