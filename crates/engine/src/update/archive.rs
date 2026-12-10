#![doc = "Bounded extraction of the Clams executable from verified `.tar.xz` and `.zip` release archives."]

use std::io::{Cursor, Read as _};
use std::path::{Component, Path};

use lzma_rust2::XzReader;
use tar::Archive;
use zip::ZipArchive;

use super::UpdateError;
use super::target::{ArchiveFormat, ReleaseTarget};

#[doc = "Largest release archive download accepted, in bytes (128 MiB)."]
pub const MAX_ARCHIVE_BYTES: usize = 128 * 1024 * 1024;
#[doc = "Largest extracted executable accepted, in bytes (128 MiB)."]
pub const MAX_BINARY_BYTES: usize = 128 * 1024 * 1024;

#[doc = "Extracts the single Clams executable for `target` from `archive_bytes`."]
pub(super) fn extract_binary(
    target: ReleaseTarget,
    archive_bytes: &[u8],
) -> Result<Vec<u8>, UpdateError> {
    match target.archive_format() {
        ArchiveFormat::TarXz => extract_tar_xz(target, archive_bytes),
        ArchiveFormat::Zip => extract_zip(target, archive_bytes),
    }
}

fn extract_tar_xz(target: ReleaseTarget, archive_bytes: &[u8]) -> Result<Vec<u8>, UpdateError> {
    let artifact = target.archive_name();
    let binary_name = target.binary_name();
    let decoder = XzReader::new(Cursor::new(archive_bytes), true);
    let mut archive = Archive::new(decoder);
    let entries = archive.entries().map_err(|error| UpdateError::Archive {
        artifact: artifact.to_owned(),
        reason: format!("could not read tar entries: {error}"),
    })?;
    let mut found: Option<Vec<u8>> = None;
    for entry_result in entries {
        let mut entry = entry_result.map_err(|error| UpdateError::Archive {
            artifact: artifact.to_owned(),
            reason: format!("corrupt tar entry: {error}"),
        })?;
        if !entry.header().entry_type().is_file() {
            continue;
        }
        let path = entry.path().map_err(|error| UpdateError::Archive {
            artifact: artifact.to_owned(),
            reason: format!("invalid tar entry path: {error}"),
        })?;
        if !matches_binary_path(&path, binary_name) {
            continue;
        }
        if found.is_some() {
            return Err(UpdateError::Archive {
                artifact: artifact.to_owned(),
                reason: format!("archive contains more than one `{binary_name}` executable"),
            });
        }
        found = Some(read_bounded_entry(&mut entry, artifact, MAX_BINARY_BYTES)?);
    }
    found.ok_or_else(|| UpdateError::Archive {
        artifact: artifact.to_owned(),
        reason: format!("archive does not contain `{binary_name}`"),
    })
}

fn extract_zip(target: ReleaseTarget, archive_bytes: &[u8]) -> Result<Vec<u8>, UpdateError> {
    let artifact = target.archive_name();
    let binary_name = target.binary_name();
    let mut archive =
        ZipArchive::new(Cursor::new(archive_bytes)).map_err(|error| UpdateError::Archive {
            artifact: artifact.to_owned(),
            reason: format!("could not open zip archive: {error}"),
        })?;
    let mut found: Option<Vec<u8>> = None;
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|error| UpdateError::Archive {
                artifact: artifact.to_owned(),
                reason: format!("corrupt zip entry: {error}"),
            })?;
        if !entry.is_file() || entry.is_symlink() {
            continue;
        }
        let Some(path) = entry.enclosed_name() else {
            continue;
        };
        if !matches_binary_path(&path, binary_name) {
            continue;
        }
        if found.is_some() {
            return Err(UpdateError::Archive {
                artifact: artifact.to_owned(),
                reason: format!("archive contains more than one `{binary_name}` executable"),
            });
        }
        found = Some(read_bounded_entry(&mut entry, artifact, MAX_BINARY_BYTES)?);
    }
    found.ok_or_else(|| UpdateError::Archive {
        artifact: artifact.to_owned(),
        reason: format!("archive does not contain `{binary_name}`"),
    })
}

fn read_bounded_entry(
    reader: &mut impl std::io::Read,
    artifact: &str,
    limit: usize,
) -> Result<Vec<u8>, UpdateError> {
    let max_read = u64::try_from(limit).unwrap_or(u64::MAX).saturating_add(1);
    let mut bytes = Vec::new();
    reader
        .take(max_read)
        .read_to_end(&mut bytes)
        .map_err(|error| UpdateError::Archive {
            artifact: artifact.to_owned(),
            reason: format!("could not decompress executable: {error}"),
        })?;
    if bytes.is_empty() {
        return Err(UpdateError::Archive {
            artifact: artifact.to_owned(),
            reason: "extracted executable is empty".to_owned(),
        });
    }
    if bytes.len() > limit {
        return Err(UpdateError::Archive {
            artifact: artifact.to_owned(),
            reason: format!("extracted executable exceeds the {limit}-byte limit"),
        });
    }
    Ok(bytes)
}

#[doc = "Accepts `<binary>` or `<single-dir>/<binary>` with strictly normal path components."]
fn matches_binary_path(path: &Path, binary_name: &str) -> bool {
    let mut components = path.components();
    let Some(first) = components.next() else {
        return false;
    };
    let Component::Normal(first_name) = first else {
        return false;
    };
    match components.next() {
        None => first_name == binary_name,
        Some(Component::Normal(second_name)) => {
            components.next().is_none() && second_name == binary_name
        }
        Some(_) => false,
    }
}
