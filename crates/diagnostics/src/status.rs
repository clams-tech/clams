#![doc = r" Inspection of a stored capture into its reported status."]
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use crate::failure::Failure;
use crate::manifest::{
    EVENTS_NAME, MANIFEST_NAME, MAX_MANIFEST_BYTES, MAX_REASON_ROWS, MAX_RUN_BYTES,
    MAX_SUMMARY_BYTES, Manifest, REFUSALS_DIR, SUMMARY_NAME,
};
use crate::paths::{list_refusal_files, validate_root, validate_root_layout, validate_run_layout};
use crate::summary::{CaptureStatus, CaptureSummary, SpanSummary};
use crate::{CaptureState, InspectionReason, MAX_SELECTED_ROOTS, Reason, RunId, SafetyReason};

#[doc = r" Reads one bounded manifest and summary without changing the diagnostics root."]
#[doc = r" The paths are checked against selected data roots and Clams root manifests; the"]
#[doc = r" callback must perform only the engine's read-only root-manifest probe."]
pub fn inspect(
    diagnostics_root: &Path,
    run_id: RunId,
    selected_data_roots: &[PathBuf],
    root_probe: fn(&Path) -> io::Result<bool>,
) -> CaptureStatus {
    if selected_data_roots.len() > MAX_SELECTED_ROOTS {
        return CaptureStatus::unavailable(
            run_id,
            Reason::Safety(SafetyReason::TooManySelectedRoots),
        );
    }
    let (manifest, artifact_dir) =
        match read_manifest(diagnostics_root, &run_id, selected_data_roots, root_probe) {
            Ok(value) => value,
            Err(reason) => return CaptureStatus::unavailable(run_id, reason),
        };
    let mut status = CaptureStatus {
        run_id,
        capture_kind: Some(manifest.capture_kind),
        state: manifest.state,
        reasons: manifest.safe_reasons(),
        dropped_records: manifest.dropped_records,
        reserved_bytes: manifest.reserved_bytes,
        artifact_bytes: manifest.artifact_bytes,
        summary: None,
    };
    if let Some(artifact_dir) = artifact_dir {
        inspect_summary(&mut status, &manifest, &artifact_dir);
    }
    status
}

fn read_manifest(
    diagnostics_root: &Path,
    run_id: &RunId,
    selected_data_roots: &[PathBuf],
    root_probe: fn(&Path) -> io::Result<bool>,
) -> Result<(Manifest, Option<PathBuf>), Reason> {
    let root = validate_root(diagnostics_root, selected_data_roots, root_probe)?;
    let run_directories = validate_root_layout(&root)?;
    let run_dir = root.join(run_id.as_str());
    let refused = !run_directories.iter().any(|path| path == &run_dir);
    let (manifest_path, artifact_dir) = if refused {
        let refusal_path = root.join(REFUSALS_DIR).join(format!("{run_id}.json"));
        let refusal_files = list_refusal_files(&root)?;
        if !refusal_files.iter().any(|path| path == &refusal_path) {
            return Err(Reason::Inspection(InspectionReason::ManifestMissing));
        }
        (refusal_path, None)
    } else {
        validate_run_layout(&run_dir)?;
        (run_dir.join(MANIFEST_NAME), Some(run_dir.clone()))
    };
    let manifest_bytes = match read_bounded(
        &manifest_path,
        MAX_MANIFEST_BYTES,
        Reason::Inspection(InspectionReason::ManifestReadFailed),
        Reason::Inspection(InspectionReason::ManifestInvalid),
    ) {
        Ok(Some(bytes)) => bytes,
        Ok(None) => return Err(Reason::Inspection(InspectionReason::ManifestMissing)),
        Err(failure) => return Err(failure.into()),
    };
    let manifest = match serde_json::from_slice::<Manifest>(&manifest_bytes) {
        Ok(manifest)
            if manifest.valid()
                && manifest.run_id.as_str() == run_id.as_str()
                && (if refused {
                    manifest.state == CaptureState::Refused
                } else {
                    manifest.state != CaptureState::Refused
                }) =>
        {
            manifest
        }
        _ => return Err(Reason::Inspection(InspectionReason::ManifestInvalid)),
    };
    Ok((manifest, artifact_dir))
}

fn inspect_summary(status: &mut CaptureStatus, manifest: &Manifest, artifact_dir: &Path) {
    if manifest.state == CaptureState::Complete
        && (!manifest.reasons.is_empty()
            || manifest.dropped_records > 0
            || manifest.reserved_bytes > 0)
    {
        status.state = CaptureState::Incomplete;
        add_reason(
            &mut status.reasons,
            Reason::Inspection(InspectionReason::ManifestInvalid),
        );
    }

    let summary_path = artifact_dir.join(SUMMARY_NAME);
    match read_bounded(
        &summary_path,
        MAX_SUMMARY_BYTES,
        Reason::Inspection(InspectionReason::SummaryReadFailed),
        Reason::Inspection(InspectionReason::SummaryInvalid),
    ) {
        Ok(Some(bytes)) => match serde_json::from_slice::<CaptureSummary>(&bytes) {
            Ok(summary)
                if valid_summary(&summary, manifest.capture_kind)
                    && manifest.artifact_bytes <= MAX_RUN_BYTES =>
            {
                status.summary = Some(summary);
                if manifest.state == CaptureState::Complete
                    && !artifact_bytes_match(manifest, artifact_dir, bytes.len())
                {
                    status.state = CaptureState::Incomplete;
                    add_reason(
                        &mut status.reasons,
                        Reason::Inspection(InspectionReason::ManifestInvalid),
                    );
                }
            }
            _ => {
                status.state = CaptureState::Incomplete;
                add_reason(
                    &mut status.reasons,
                    Reason::Inspection(InspectionReason::SummaryInvalid),
                );
            }
        },
        Ok(None) if manifest.state == CaptureState::Complete => {
            status.state = CaptureState::Incomplete;
            add_reason(
                &mut status.reasons,
                Reason::Inspection(InspectionReason::SummaryMissing),
            );
        }
        Ok(None) => {}
        Err(failure) => {
            status.state = CaptureState::Incomplete;
            add_reason(&mut status.reasons, failure.reason());
        }
    }
}

fn artifact_bytes_match(manifest: &Manifest, artifact_dir: &Path, summary_bytes: usize) -> bool {
    let events_path = artifact_dir.join(EVENTS_NAME);
    let Ok(metadata) = fs::symlink_metadata(events_path) else {
        return false;
    };
    if metadata.file_type().is_symlink() || !metadata.is_file() || metadata.len() > MAX_RUN_BYTES {
        return false;
    }
    let Ok(summary_bytes) = u64::try_from(summary_bytes) else {
        return false;
    };
    let Some(artifact_bytes) = metadata.len().checked_add(summary_bytes) else {
        return false;
    };
    artifact_bytes <= MAX_RUN_BYTES && manifest.artifact_bytes == artifact_bytes
}

fn read_bounded(
    path: &Path,
    maximum: u64,
    read_failure: Reason,
    oversize: Reason,
) -> Result<Option<Vec<u8>>, Failure> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
            return Err(Reason::Safety(SafetyReason::UnsafeLayout).into());
        }
        Ok(metadata) if metadata.len() > maximum => {
            return Err(oversize.into());
        }
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(Failure::caused(read_failure, error)),
    }
    let file = File::open(path).map_err(Failure::because(read_failure))?;
    if !file
        .metadata()
        .map_err(Failure::because(read_failure))?
        .is_file()
    {
        return Err(Reason::Safety(SafetyReason::UnsafeLayout).into());
    }
    let mut bytes = Vec::new();
    file.take(maximum.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(Failure::because(read_failure))?;
    if u64::try_from(bytes.len()).map_err(Failure::because(oversize))? > maximum {
        return Err(oversize.into());
    }
    Ok(Some(bytes))
}

fn valid_summary(summary: &CaptureSummary, capture_kind: crate::CaptureKind) -> bool {
    summary.schema_version == 1
        && summary.span_rows.len() <= 128
        && valid_resource(summary, capture_kind)
        && valid_span_rows(summary)
}

#[doc = r" Requires resource samples exactly for resource-sampling captures, with"]
#[doc = r" consistent per-role counts and CPU maxima."]
fn valid_resource(summary: &CaptureSummary, capture_kind: crate::CaptureKind) -> bool {
    let expects_resource = capture_kind == crate::CaptureKind::ResourceSampling;
    if summary.resource.is_some() != expects_resource {
        return false;
    }
    summary.resource.is_none_or(|resource| {
        [resource.target, resource.wrapper].into_iter().all(|role| {
            role.cpu_sample_count <= role.sample_count
                && role
                    .max_cpu_percent
                    .is_none_or(|value| value.is_finite() && value >= 0.0)
        })
    })
}

#[doc = r" Requires valid, unique span rows whose total count fits the recorded count."]
fn valid_span_rows(summary: &CaptureSummary) -> bool {
    let mut span_count = 0_u64;
    for (index, row) in summary.span_rows.iter().enumerate() {
        if !valid_span(row) {
            return false;
        }
        if summary.span_rows.iter().take(index).any(|previous| {
            previous.operation == row.operation
                && previous.stage == row.stage
                && previous.outcome == row.outcome
                && previous.provider == row.provider
        }) {
            return false;
        }
        span_count = match span_count.checked_add(row.count) {
            Some(total) => total,
            None => return false,
        };
    }
    span_count <= summary.record_count
}

fn valid_span(row: &SpanSummary) -> bool {
    row.count > 0
        && row.work_items_observed <= row.count
        && row.work_items_total.is_some() == (row.work_items_observed > 0)
        && row.duration_ns_max <= row.duration_ns_total
}

fn add_reason(reasons: &mut Vec<Reason>, reason: Reason) {
    if reasons.contains(&reason) || reasons.len() >= MAX_REASON_ROWS {
        return;
    }
    reasons.push(reason);
}

