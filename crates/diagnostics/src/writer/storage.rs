#![doc = r" Diagnostics root creation, capture admission and refusal outcomes."]
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::collector::Shared;
use crate::failure::Failure;
use crate::manifest::{
    MAX_MANIFEST_BYTES, MAX_REASON_ROWS, MAX_RETENTION_BYTES, MAX_RUN_BYTES, MAX_STATUS_BYTES,
    Manifest, REFUSALS_DIR,
};
use crate::paths::{
    MAX_RUNS, RETENTION_LOCK, list_refusal_files, validate_root, validate_root_layout,
    validate_run_layout,
};
use crate::{
    CaptureState, CollectionReason, FinishOutcome, InspectionReason, ProcessReason, Reason,
    RetentionReason, RunId, SafetyReason,
};
use fs4::FileExt;

mod manifest;
mod usage;
pub(super) use manifest::{
    publish_manifest_temporary, replace_manifest_temporary, write_manifest,
    write_manifest_temporary,
};
use usage::scan_usage;

pub(super) fn create_diagnostics_root(root: &Path) -> io::Result<()> {
    match fs::symlink_metadata(root) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
            return Err(io::Error::other("diagnostics root is not a real directory"));
        }
        Ok(_) => return Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    let mut builder = DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    match builder.create(root) {
        Ok(()) => Ok(()),
        Err(error) => match fs::symlink_metadata(root) {
            Ok(metadata) if !metadata.file_type().is_symlink() && metadata.is_dir() => Ok(()),
            _ => Err(error),
        },
    }
}

pub(super) fn refused(failure: &Failure) -> FinishOutcome {
    FinishOutcome::Refused(failure.reason())
}

pub(super) fn unavailable(failure: &Failure) -> FinishOutcome {
    FinishOutcome::Unavailable(failure.reason())
}

pub(super) fn admit(root: &Path, run_dir: &Path, run_id: &RunId) -> Result<File, FinishOutcome> {
    validate_root_layout(root).map_err(|failure| refused(&failure))?;
    let lock = acquire_lock(root).map_err(|failure| {
        refused(&Failure::caused(
            Reason::Retention(RetentionReason::RetentionBusy),
            failure,
        ))
    })?;
    match admit_locked(root, run_dir, run_id) {
        Ok(()) => Ok(lock),
        Err(outcome) => {
            drop(FileExt::unlock(&lock));
            Err(outcome)
        }
    }
}

fn admit_locked(root: &Path, run_dir: &Path, run_id: &RunId) -> Result<(), FinishOutcome> {
    let runs = validate_root_layout(root).map_err(|failure| refused(&failure))?;
    let refusal_files = list_refusal_files(root).map_err(|failure| refused(&failure))?;
    let unsafe_layout = || refused(&Reason::Safety(SafetyReason::UnsafeLayout).into());
    if runs.iter().any(|path| path == run_dir) {
        return Err(unsafe_layout());
    }
    if refusal_files
        .iter()
        .any(|path| path.file_stem().and_then(|stem| stem.to_str()) == Some(run_id.as_str()))
    {
        return Err(unsafe_layout());
    }
    let usage = scan_usage(root, &runs).map_err(|failure| refused(&failure))?;
    let limit_reached =
        || refused(&Reason::Retention(RetentionReason::RetentionLimitReached).into());
    if usage.run_count >= MAX_RUNS
        || usage
            .status_bytes
            .checked_add(MAX_MANIFEST_BYTES.saturating_mul(2))
            .is_none_or(|bytes| bytes > MAX_STATUS_BYTES)
    {
        return Err(limit_reached());
    }
    if usage
        .artifact_bytes
        .checked_add(MAX_RUN_BYTES)
        .is_none_or(|bytes| bytes > MAX_RETENTION_BYTES)
    {
        return Err(limit_reached());
    }
    create_private_dir(run_dir).map_err(|error| {
        unavailable(&Failure::caused(
            Reason::Process(ProcessReason::WriteFailed),
            error,
        ))
    })?;
    validate_run_layout(run_dir).map_err(|failure| refused(&failure))
}

pub(super) fn acquire_lock(root: &Path) -> Result<File, Failure> {
    let path = root.join(RETENTION_LOCK);
    let metadata = fs::symlink_metadata(&path);
    if let Ok(metadata) = metadata
        && (metadata.file_type().is_symlink() || !metadata.is_file())
    {
        return Err(Reason::Safety(SafetyReason::UnsafeLayout).into());
    }
    let lock = private_open_options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
        .map_err(Failure::because(Reason::Retention(
            RetentionReason::RetentionBusy,
        )))?;
    let metadata = fs::symlink_metadata(&path)
        .map_err(Failure::because(Reason::Safety(SafetyReason::UnsafeLayout)))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(Reason::Safety(SafetyReason::UnsafeLayout).into());
    }
    FileExt::try_lock(&lock).map_err(Failure::because(Reason::Retention(
        RetentionReason::RetentionBusy,
    )))?;
    Ok(lock)
}

pub(super) fn record_refusal(
    diagnostics_root: &Path,
    run_id: &RunId,
    capture_kind: crate::CaptureKind,
    selected_data_roots: &[PathBuf],
    root_probe: fn(&Path) -> io::Result<bool>,
    reason: Reason,
) -> Result<(), Failure> {
    let root = validate_root(diagnostics_root, selected_data_roots, root_probe)?;
    validate_root_layout(&root)?;
    let lock = acquire_lock(&root)?;
    let result = persist_refusal_locked(&root, run_id, capture_kind, reason);
    drop(FileExt::unlock(&lock));
    result
}

fn persist_refusal_locked(
    root: &Path,
    run_id: &RunId,
    capture_kind: crate::CaptureKind,
    reason: Reason,
) -> Result<(), Failure> {
    admit_refusal(root, run_id)?;
    let refusal_dir = root.join(REFUSALS_DIR);
    ensure_refusal_dir(&refusal_dir)?;
    let mut manifest = Manifest::collecting(run_id.clone(), capture_kind);
    manifest.state = CaptureState::Refused;
    manifest.reasons = vec![reason];
    manifest.reserved_bytes = 0;
    manifest.artifact_bytes = 0;
    let bytes = serde_json::to_vec(&manifest).map_err(Failure::because(Reason::Process(
        ProcessReason::WriteFailed,
    )))?;
    if u64::try_from(bytes.len()).map_err(Failure::because(Reason::Process(
        ProcessReason::WriteFailed,
    )))? > MAX_MANIFEST_BYTES
    {
        return Err(Reason::Inspection(InspectionReason::ManifestInvalid).into());
    }
    let path = refusal_dir.join(format!("{run_id}.json"));
    let mut file = create_private_file(&path).map_err(Failure::because(Reason::Process(
        ProcessReason::WriteFailed,
    )))?;
    file.write_all(&bytes)
        .and_then(|()| file.sync_all())
        .map_err(Failure::because(Reason::Process(
            ProcessReason::WriteFailed,
        )))?;
    sync_directory(&refusal_dir).map_err(Failure::because(Reason::Process(
        ProcessReason::WriteFailed,
    )))
}

fn admit_refusal(root: &Path, run_id: &RunId) -> Result<(), Failure> {
    let runs = validate_root_layout(root)?;
    let refusal_files = list_refusal_files(root)?;
    let run_dir = root.join(run_id.as_str());
    if runs.iter().any(|path| path == &run_dir)
        || refusal_files
            .iter()
            .any(|path| path.file_stem().and_then(|stem| stem.to_str()) == Some(run_id.as_str()))
    {
        return Err(Reason::Safety(SafetyReason::UnsafeLayout).into());
    }
    let usage = scan_usage(root, &runs)?;
    if usage.run_count >= MAX_RUNS
        || usage
            .status_bytes
            .checked_add(MAX_MANIFEST_BYTES)
            .is_none_or(|bytes| bytes > MAX_STATUS_BYTES)
    {
        return Err(Reason::Retention(RetentionReason::RetentionLimitReached).into());
    }
    Ok(())
}

fn ensure_refusal_dir(refusal_dir: &Path) -> Result<(), Failure> {
    match fs::symlink_metadata(refusal_dir) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
            return Err(Reason::Safety(SafetyReason::UnsafeLayout).into());
        }
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            create_private_dir(refusal_dir).map_err(Failure::because(Reason::Process(
                ProcessReason::WriteFailed,
            )))?;
        }
        Err(error) => {
            return Err(Failure::caused(
                Reason::Process(ProcessReason::WriteFailed),
                error,
            ));
        }
    }
    Ok(())
}

pub(super) fn write_atomic_bytes(
    root: &Path,
    temporary: &str,
    destination: &str,
    bytes: &[u8],
) -> io::Result<()> {
    let temp_path = root.join(temporary);
    let destination_path = root.join(destination);
    let mut file = create_private_file(&temp_path)?;
    file.write_all(bytes)?;
    file.flush()?;
    file.sync_all()?;
    drop(file);
    fs::rename(temp_path, destination_path)?;
    sync_directory(root)
}

fn sync_directory(path: &Path) -> io::Result<()> {
    File::open(path)?.sync_all()
}

fn create_private_dir(path: &Path) -> io::Result<()> {
    let mut builder = DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(path)
}

pub(super) fn create_private_file(path: &Path) -> io::Result<File> {
    private_open_options()
        .write(true)
        .create_new(true)
        .open(path)
}

fn private_open_options() -> OpenOptions {
    let mut options = OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options
}

pub(super) fn finalize_without_events(
    run_dir: &Path,
    manifest: &mut Manifest,
    shared: &Shared,
) -> io::Result<()> {
    manifest.state = CaptureState::Incomplete;
    manifest.reasons = capped_reasons(shared.reasons());
    manifest.dropped_records = shared.dropped_records();
    manifest.reserved_bytes = MAX_RUN_BYTES;
    write_manifest(run_dir, manifest, true)
}

pub(super) fn capped_reasons(mut reasons: Vec<Reason>) -> Vec<Reason> {
    if reasons.len() > MAX_REASON_ROWS {
        reasons.truncate(MAX_REASON_ROWS.saturating_sub(1));
        reasons.push(Reason::Collection(CollectionReason::ReasonLimitReached));
    }
    reasons
}
