#![doc = r" Diagnostics root validation, symlink-free resolution and run directory layout."]
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use crate::failure::Failure;
use crate::manifest::{
    EVENTS_NAME, MANIFEST_NAME, MANIFEST_TEMP, MAX_MANIFEST_BYTES, MAX_RUN_BYTES,
    MAX_SUMMARY_BYTES, REFUSALS_DIR, SUMMARY_NAME, SUMMARY_TEMP,
};
use crate::{CollectionReason, MAX_SELECTED_ROOTS, Reason, RetentionReason, RunId, SafetyReason};

pub(crate) const MAX_RUNS: usize = 1_000;
pub(crate) const MAX_PATH_BYTES: usize = 4_096;
pub(crate) const RETENTION_LOCK: &str = ".retention.lock";

pub(crate) fn validate_root(
    diagnostics_root: &Path,
    selected_data_roots: &[PathBuf],
    root_probe: fn(&Path) -> io::Result<bool>,
) -> Result<PathBuf, Failure> {
    if selected_data_roots.len() > MAX_SELECTED_ROOTS {
        return Err(Reason::Safety(SafetyReason::TooManySelectedRoots).into());
    }
    let diagnostics_root = resolve_without_symlinks(diagnostics_root)?;
    for selected in selected_data_roots {
        let selected = resolve_without_symlinks(selected)?;
        if overlaps(&diagnostics_root, &selected) {
            return Err(Reason::Safety(SafetyReason::SelectedDataRoot).into());
        }
    }

    let mut ancestor = Some(diagnostics_root.as_path());
    while let Some(path) = ancestor {
        match root_probe(path) {
            Ok(true) => return Err(Reason::Safety(SafetyReason::ClamsRootFound).into()),
            Ok(false) => {}
            Err(error) => {
                return Err(Failure::caused(
                    Reason::Safety(SafetyReason::RootProbeFailed),
                    error,
                ));
            }
        }
        ancestor = path.parent();
    }
    Ok(diagnostics_root)
}

pub(crate) fn resolve_without_symlinks(path: &Path) -> Result<PathBuf, Failure> {
    if path.as_os_str().len() > MAX_PATH_BYTES {
        return Err(Reason::Safety(SafetyReason::UnsafeLayout).into());
    }
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(Failure::because(Reason::Safety(SafetyReason::UnsafeLayout)))?
            .join(path)
    };
    let mut normalized = PathBuf::new();
    for component in absolute.components() {
        match component {
            Component::Prefix(prefix) => normalized.push(prefix.as_os_str()),
            Component::RootDir => normalized.push(component.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => return Err(Reason::Safety(SafetyReason::UnsafeLayout).into()),
            Component::Normal(part) => normalized.push(part),
        }
    }

    let mut prefix = PathBuf::new();
    for component in normalized.components() {
        prefix.push(component.as_os_str());
        match fs::symlink_metadata(&prefix) {
            Ok(metadata) => {
                if metadata.file_type().is_symlink() {
                    return Err(Reason::Safety(SafetyReason::UnsafeLayout).into());
                }
                if prefix != normalized && !metadata.is_dir() {
                    return Err(Reason::Safety(SafetyReason::UnsafeLayout).into());
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(normalized);
            }
            Err(error) => {
                return Err(Failure::caused(
                    Reason::Safety(SafetyReason::UnsafeLayout),
                    error,
                ));
            }
        }
    }
    fs::canonicalize(&normalized)
        .map_err(Failure::because(Reason::Safety(SafetyReason::UnsafeLayout)))
}

pub(crate) fn validate_root_layout(root: &Path) -> Result<Vec<PathBuf>, Failure> {
    let metadata = match fs::symlink_metadata(root) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => {
            return Err(Failure::caused(
                Reason::Safety(SafetyReason::UnsafeLayout),
                error,
            ));
        }
    };
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(Reason::Safety(SafetyReason::UnsafeLayout).into());
    }

    let entries =
        fs::read_dir(root).map_err(Failure::because(Reason::Safety(SafetyReason::UnsafeLayout)))?;
    let mut runs = Vec::new();
    let mut has_refusal_area = false;
    for entry in entries.take(MAX_RUNS.saturating_add(3)) {
        let entry = entry.map_err(Failure::because(Reason::Safety(SafetyReason::UnsafeLayout)))?;
        match classify_root_entry(&entry)? {
            RootEntry::RetentionLock => {}
            RootEntry::RefusalArea => has_refusal_area = true,
            RootEntry::Run(path) => runs.push(path),
        }
    }
    if runs.len() > MAX_RUNS {
        return Err(Reason::Safety(SafetyReason::UnsafeLayout).into());
    }
    let refusal_count = if has_refusal_area {
        list_refusal_files(root)?.len()
    } else {
        0
    };
    if runs.len().saturating_add(refusal_count) > MAX_RUNS {
        return Err(Reason::Safety(SafetyReason::UnsafeLayout).into());
    }
    Ok(runs)
}

enum RootEntry {
    RetentionLock,
    RefusalArea,
    Run(PathBuf),
}

fn classify_root_entry(entry: &fs::DirEntry) -> Result<RootEntry, Failure> {
    let name = entry.file_name();
    let path = entry.path();
    if name == RETENTION_LOCK {
        require_real_entry(&path, fs::Metadata::is_file)?;
        return Ok(RootEntry::RetentionLock);
    }
    if name == REFUSALS_DIR {
        require_real_entry(&path, fs::Metadata::is_dir)?;
        return Ok(RootEntry::RefusalArea);
    }
    let Some(name) = name.to_str() else {
        return Err(Reason::Safety(SafetyReason::UnsafeLayout).into());
    };
    if RunId::parse(name).is_err() {
        return Err(Reason::Safety(SafetyReason::UnsafeLayout).into());
    }
    require_real_entry(&path, fs::Metadata::is_dir)?;
    Ok(RootEntry::Run(path))
}

fn require_real_entry(path: &Path, has_kind: fn(&fs::Metadata) -> bool) -> Result<(), Failure> {
    let metadata = fs::symlink_metadata(path)
        .map_err(Failure::because(Reason::Safety(SafetyReason::UnsafeLayout)))?;
    if metadata.file_type().is_symlink() || !has_kind(&metadata) {
        return Err(Reason::Safety(SafetyReason::UnsafeLayout).into());
    }
    Ok(())
}

pub(crate) fn list_refusal_files(root: &Path) -> Result<Vec<PathBuf>, Failure> {
    let directory = root.join(REFUSALS_DIR);
    let metadata = match fs::symlink_metadata(&directory) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => {
            return Err(Failure::caused(
                Reason::Safety(SafetyReason::UnsafeLayout),
                error,
            ));
        }
    };
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(Reason::Safety(SafetyReason::UnsafeLayout).into());
    }
    let mut files = Vec::new();
    for entry in fs::read_dir(&directory)
        .map_err(Failure::because(Reason::Safety(SafetyReason::UnsafeLayout)))?
        .take(MAX_RUNS.saturating_add(1))
    {
        let entry = entry.map_err(Failure::because(Reason::Safety(SafetyReason::UnsafeLayout)))?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            return Err(Reason::Safety(SafetyReason::UnsafeLayout).into());
        };
        let Some(run_id) = name.strip_suffix(".json") else {
            return Err(Reason::Safety(SafetyReason::UnsafeLayout).into());
        };
        if RunId::parse(run_id).is_err() {
            return Err(Reason::Safety(SafetyReason::UnsafeLayout).into());
        }
        let path = entry.path();
        let metadata = fs::symlink_metadata(&path)
            .map_err(Failure::because(Reason::Safety(SafetyReason::UnsafeLayout)))?;
        if metadata.file_type().is_symlink()
            || !metadata.is_file()
            || metadata.len() > MAX_MANIFEST_BYTES
        {
            return Err(Reason::Safety(SafetyReason::UnsafeLayout).into());
        }
        files.push(path);
    }
    if files.len() > MAX_RUNS {
        return Err(Reason::Safety(SafetyReason::UnsafeLayout).into());
    }
    Ok(files)
}

pub(crate) fn validate_run_layout(run_dir: &Path) -> Result<(), Failure> {
    let metadata = fs::symlink_metadata(run_dir)
        .map_err(Failure::because(Reason::Safety(SafetyReason::UnsafeLayout)))?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(Reason::Safety(SafetyReason::UnsafeLayout).into());
    }
    let allowed = [
        EVENTS_NAME,
        MANIFEST_NAME,
        MANIFEST_TEMP,
        SUMMARY_NAME,
        SUMMARY_TEMP,
    ];
    let mut total_bytes = 0_u64;
    for entry in fs::read_dir(run_dir)
        .map_err(Failure::because(Reason::Safety(SafetyReason::UnsafeLayout)))?
        .take(allowed.len().saturating_add(1))
    {
        let entry = entry.map_err(Failure::because(Reason::Safety(SafetyReason::UnsafeLayout)))?;
        let name = entry.file_name();
        if !allowed.iter().any(|allowed| name == *allowed) {
            return Err(Reason::Safety(SafetyReason::UnsafeLayout).into());
        }
        let metadata = fs::symlink_metadata(entry.path())
            .map_err(Failure::because(Reason::Safety(SafetyReason::UnsafeLayout)))?;
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Err(Reason::Safety(SafetyReason::UnsafeLayout).into());
        }
        let max_bytes = match name.to_str() {
            Some(EVENTS_NAME) => MAX_RUN_BYTES,
            Some(SUMMARY_NAME | SUMMARY_TEMP) => MAX_SUMMARY_BYTES,
            Some(MANIFEST_NAME | MANIFEST_TEMP) => MAX_MANIFEST_BYTES,
            _ => return Err(Reason::Safety(SafetyReason::UnsafeLayout).into()),
        };
        if metadata.len() > max_bytes {
            return Err(Reason::Safety(SafetyReason::UnsafeLayout).into());
        }
        total_bytes = total_bytes
            .checked_add(metadata.len())
            .ok_or(Reason::Collection(CollectionReason::CounterOverflow))?;
        if total_bytes > MAX_RUN_BYTES {
            return Err(Reason::Retention(RetentionReason::ArtifactLimitReached).into());
        }
    }
    Ok(())
}

pub(crate) fn overlaps(left: &Path, right: &Path) -> bool {
    left.starts_with(right) || right.starts_with(left)
}
