#![doc = r" Manifest encoding and synced file creation."]
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::Path;

use super::create_private_file;
use crate::manifest::{MANIFEST_NAME, MANIFEST_TEMP, MAX_MANIFEST_BYTES, Manifest};

pub(in crate::writer) fn write_manifest(
    run_dir: &Path,
    manifest: &Manifest,
    replace: bool,
) -> io::Result<()> {
    let bytes = encode_manifest(manifest)?;
    if replace {
        let path = run_dir.join(MANIFEST_NAME);
        let metadata = fs::symlink_metadata(&path)?;
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Err(io::Error::other("manifest is not a regular file"));
        }
        let mut file = OpenOptions::new().write(true).truncate(true).open(path)?;
        file.write_all(&bytes)?;
        file.sync_all()
    } else {
        write_new_synced_file(&run_dir.join(MANIFEST_NAME), &bytes)
    }
}

pub(in crate::writer) fn write_manifest_temporary(
    run_dir: &Path,
    manifest: &Manifest,
) -> io::Result<()> {
    write_new_synced_file(&run_dir.join(MANIFEST_TEMP), &encode_manifest(manifest)?)
}

pub(in crate::writer) fn replace_manifest_temporary(
    run_dir: &Path,
    manifest: &Manifest,
) -> io::Result<()> {
    let path = run_dir.join(MANIFEST_TEMP);
    let metadata = fs::symlink_metadata(&path)?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(io::Error::other("temporary manifest is not a regular file"));
    }
    let bytes = encode_manifest(manifest)?;
    let mut file = OpenOptions::new().write(true).truncate(true).open(path)?;
    file.write_all(&bytes)?;
    file.flush()?;
    file.sync_all()
}

pub(in crate::writer) fn publish_manifest_temporary(run_dir: &Path) -> io::Result<()> {
    let temporary = run_dir.join(MANIFEST_TEMP);
    let metadata = fs::symlink_metadata(&temporary)?;
    if metadata.file_type().is_symlink()
        || !metadata.is_file()
        || metadata.len() > MAX_MANIFEST_BYTES
    {
        return Err(io::Error::other("temporary manifest is unsafe"));
    }
    let destination = run_dir.join(MANIFEST_NAME);
    let metadata = fs::symlink_metadata(&destination)?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(io::Error::other("manifest is not a regular file"));
    }
    fs::rename(temporary, destination)
}

fn encode_manifest(manifest: &Manifest) -> io::Result<Vec<u8>> {
    let bytes = serde_json::to_vec(manifest).map_err(io::Error::other)?;
    if u64::try_from(bytes.len()).map_err(io::Error::other)? > MAX_MANIFEST_BYTES {
        return Err(io::Error::other("manifest size limit exceeded"));
    }
    Ok(bytes)
}

fn write_new_synced_file(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = create_private_file(path)?;
    file.write_all(bytes)?;
    file.flush()?;
    file.sync_all()
}
