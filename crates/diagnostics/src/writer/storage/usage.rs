#![doc = r" Scan of stored runs for retention byte usage."]
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use crate::failure::Failure;
use crate::manifest::{
    EVENTS_NAME, MANIFEST_NAME, MANIFEST_TEMP, MAX_MANIFEST_BYTES, MAX_RUN_BYTES,
    MAX_SUMMARY_BYTES, Manifest, SUMMARY_NAME, SUMMARY_TEMP,
};
use crate::paths::{list_refusal_files, validate_run_layout};
use crate::{CaptureState, CollectionReason, InspectionReason, Reason, SafetyReason};

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Usage {
    pub(super) artifact_bytes: u64,
    pub(super) status_bytes: u64,
    pub(super) run_count: usize,
}

#[doc = r" A run manifest as seen while measuring retention. Runs whose manifest cannot be"]
#[doc = r" trusted reserve the full run budget, so admission stays conservative."]
enum RunManifest {
    Absent,
    Readable(Manifest),
    Unreadable,
}

pub(super) fn scan_usage(root: &Path, runs: &[PathBuf]) -> Result<Usage, Failure> {
    let refusal_files = list_refusal_files(root)?;
    let mut usage = Usage {
        run_count: runs.len().saturating_add(refusal_files.len()),
        ..Usage::default()
    };
    for run_dir in runs {
        validate_run_layout(run_dir)?;
        let (event_bytes, summary_bytes, manifest_bytes, manifest) = inspect_run_sizes(run_dir)?;
        usage.status_bytes = usage
            .status_bytes
            .checked_add(manifest_bytes.max(MAX_MANIFEST_BYTES))
            .ok_or(Reason::Collection(CollectionReason::CounterOverflow))?;
        let reservation = match manifest {
            RunManifest::Readable(manifest)
                if manifest.valid() && manifest.state == CaptureState::Collecting =>
            {
                MAX_RUN_BYTES
            }
            RunManifest::Readable(manifest) if manifest.valid() && manifest.reserved_bytes > 0 => {
                manifest.reserved_bytes.max(MAX_RUN_BYTES)
            }
            RunManifest::Readable(manifest) if manifest.valid() => event_bytes
                .checked_add(summary_bytes)
                .ok_or(Reason::Collection(CollectionReason::CounterOverflow))?,
            RunManifest::Readable(_) | RunManifest::Unreadable | RunManifest::Absent => {
                MAX_RUN_BYTES
            }
        };
        usage.artifact_bytes = usage
            .artifact_bytes
            .checked_add(reservation)
            .ok_or(Reason::Collection(CollectionReason::CounterOverflow))?;
    }
    for refusal_file in refusal_files {
        let metadata = fs::symlink_metadata(refusal_file)
            .map_err(Failure::because(Reason::Safety(SafetyReason::UnsafeLayout)))?;
        usage.status_bytes = usage
            .status_bytes
            .checked_add(metadata.len().max(MAX_MANIFEST_BYTES))
            .ok_or(Reason::Collection(CollectionReason::CounterOverflow))?;
    }
    Ok(usage)
}

fn inspect_run_sizes(run_dir: &Path) -> Result<(u64, u64, u64, RunManifest), Failure> {
    let file_size = |name: &str| -> Result<u64, Failure> {
        match fs::symlink_metadata(run_dir.join(name)) {
            Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
                Err(Reason::Safety(SafetyReason::UnsafeLayout).into())
            }
            Ok(metadata) => Ok(metadata.len()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(0),
            Err(error) => Err(Failure::caused(
                Reason::Safety(SafetyReason::UnsafeLayout),
                error,
            )),
        }
    };
    let events = file_size(EVENTS_NAME)?;
    let summary = file_size(SUMMARY_NAME)?;
    let summary_temp = file_size(SUMMARY_TEMP)?;
    let manifest_size = file_size(MANIFEST_NAME)?;
    let manifest_temp_size = file_size(MANIFEST_TEMP)?;
    if events > MAX_RUN_BYTES
        || summary > MAX_SUMMARY_BYTES
        || summary_temp > MAX_SUMMARY_BYTES
        || manifest_size > MAX_MANIFEST_BYTES
        || manifest_temp_size > MAX_MANIFEST_BYTES
    {
        return Err(Reason::Safety(SafetyReason::UnsafeLayout).into());
    }
    let manifest = if manifest_size == 0 {
        RunManifest::Absent
    } else {
        match read_manifest_file(&run_dir.join(MANIFEST_NAME)) {
            Ok(manifest) => RunManifest::Readable(manifest),
            Err(failure) => match failure.reason() {
                Reason::Inspection(
                    InspectionReason::ManifestReadFailed | InspectionReason::ManifestInvalid,
                ) => RunManifest::Unreadable,
                Reason::Collection(_)
                | Reason::Retention(_)
                | Reason::Safety(_)
                | Reason::Process(_)
                | Reason::Inspection(_) => return Err(failure),
            },
        }
    };
    Ok((
        events,
        summary.saturating_add(summary_temp),
        manifest_size.saturating_add(manifest_temp_size),
        manifest,
    ))
}

fn read_manifest_file(path: &Path) -> Result<Manifest, Failure> {
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(Failure::because(Reason::Inspection(
            InspectionReason::ManifestReadFailed,
        )))?
        .take(MAX_MANIFEST_BYTES.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(Failure::because(Reason::Inspection(
            InspectionReason::ManifestReadFailed,
        )))?;
    if u64::try_from(bytes.len()).map_err(Failure::because(Reason::Inspection(
        InspectionReason::ManifestInvalid,
    )))? > MAX_MANIFEST_BYTES
    {
        return Err(Reason::Inspection(InspectionReason::ManifestInvalid).into());
    }
    serde_json::from_slice(&bytes).map_err(Failure::because(Reason::Inspection(
        InspectionReason::ManifestInvalid,
    )))
}
