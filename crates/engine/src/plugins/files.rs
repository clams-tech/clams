#![doc = r" Bounded file reads, atomic durable file writes and the installed layout: one directory per plugin holding a complete version and its provenance."]

use std::fs::{self, File, OpenOptions};
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};

use clams_journal::plugin::PluginId;
use clams_plugin_host::{MAX_COMPONENT_BYTES, MAX_MANIFEST_BYTES, Manifest, PluginVersion};

use super::PluginStoreError;
use crate::seams::DurableFs;

pub(super) const COMPONENT_EXTENSION: &str = "wasm";
pub(super) const MANIFEST_EXTENSION: &str = "toml";
pub(super) const TEMPLATE_EXTENSION: &str = "csv-template";
#[doc = r" File in a plugin's directory holding the URL it was downloaded from."]
pub(super) const SOURCE_FILE: &str = "source";
#[doc = r" File in a plugin's directory holding the publisher key it is pinned to."]
pub(super) const PUBLISHER_FILE: &str = "publisher";

#[doc = r" Reads at most `maximum` bytes of `path`, rejecting a larger file."]
pub(super) fn read_bounded(path: &Path, maximum: usize) -> Result<Vec<u8>, PluginStoreError> {
    let file = File::open(path).map_err(PluginStoreError::io("open", path))?;
    let limit = u64::try_from(maximum).unwrap_or(u64::MAX).saturating_add(1);
    let mut bytes = Vec::new();
    file.take(limit)
        .read_to_end(&mut bytes)
        .map_err(PluginStoreError::io("read", path))?;
    if bytes.len() > maximum {
        return Err(PluginStoreError::TooLarge {
            path: path.to_path_buf(),
            maximum,
        });
    }
    Ok(bytes)
}

#[doc = r" Reads and parses the manifest at `path`."]
pub(super) fn read_manifest(path: &Path) -> Result<Manifest, PluginStoreError> {
    parse_manifest(path, read_bounded(path, MAX_MANIFEST_BYTES)?)
}

#[doc = r" Parses the manifest `bytes` read from `path`."]
pub(super) fn parse_manifest(path: &Path, bytes: Vec<u8>) -> Result<Manifest, PluginStoreError> {
    let text = String::from_utf8(bytes).map_err(|source| PluginStoreError::ManifestText {
        path: path.to_path_buf(),
        source,
    })?;
    Manifest::parse(&text).map_err(|source| PluginStoreError::Manifest {
        path: path.to_path_buf(),
        source,
    })
}

#[doc = r" Reads the component at `path`."]
pub(super) fn read_component(path: &Path) -> Result<Vec<u8>, PluginStoreError> {
    read_bounded(path, MAX_COMPONENT_BYTES)
}

#[doc = r" The installed file of `version` with `extension` in `plugin_directory`."]
pub(super) fn versioned(
    plugin_directory: &Path,
    version: PluginVersion,
    extension: &str,
) -> PathBuf {
    plugin_directory.join(format!("{version}.{extension}"))
}

#[doc = r" The directory a plugin's versions are installed in."]
pub(super) fn plugin_directory(directory: &Path, plugin: &PluginId) -> PathBuf {
    directory.join(plugin.as_str())
}

#[doc = "The highest complete version and its manifest path, or None if no version is installed."]
pub(super) fn installed_version(
    plugin_directory: &Path,
) -> Result<Option<(PluginVersion, PathBuf)>, PluginStoreError> {
    let entries = match std::fs::read_dir(plugin_directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(PluginStoreError::io("list", plugin_directory)(error)),
    };
    let mut best = None;
    for entry in entries {
        let path = entry
            .map_err(PluginStoreError::io("list", plugin_directory))?
            .path();
        let extension = path.extension().and_then(|extension| extension.to_str());
        let template = extension == Some(TEMPLATE_EXTENSION);
        if !template && extension != Some(MANIFEST_EXTENSION) {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) else {
            continue;
        };
        let Ok(version) = stem.parse::<PluginVersion>() else {
            continue;
        };
        if (template || versioned(plugin_directory, version, COMPONENT_EXTENSION).is_file())
            && best.as_ref().is_none_or(|(best, _)| version > *best)
        {
            best = Some((version, path));
        }
    }
    Ok(best)
}

#[doc = r" Writes `bytes` beside `path`, syncs the file, renames it over `path`, and syncs the parent directory."]
pub(super) fn write_replacing(path: &Path, bytes: &[u8]) -> Result<(), PluginStoreError> {
    replace_file(path, bytes, false)
}

#[doc = r" Atomically writes `bytes` with owner-only (`0o600` / owner-only DACL) permissions before publishing."]
pub(super) fn write_private_replacing(path: &Path, bytes: &[u8]) -> Result<(), PluginStoreError> {
    replace_file(path, bytes, true)
}

fn replace_file(path: &Path, bytes: &[u8], private: bool) -> Result<(), PluginStoreError> {
    let partial = path.with_extension("partial");
    if private {
        match fs::remove_file(&partial) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(PluginStoreError::io("remove", &partial)(error)),
        }
    }
    let mut options = OpenOptions::new();
    options.write(true);
    if private {
        options.create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
    } else {
        options.create(true).truncate(true);
    }
    let mut file = options
        .open(&partial)
        .map_err(PluginStoreError::io("write", &partial))?;
    if private && let Err(error) = clams_storage_sqlite::restrict_database(&partial) {
        drop(file);
        drop(fs::remove_file(&partial));
        return Err(PluginStoreError::io("restrict", &partial)(error));
    }
    if let Err(error) = file.write_all(bytes).and_then(|()| file.sync_all()) {
        drop(file);
        drop(fs::remove_file(&partial));
        return Err(PluginStoreError::io("write", &partial)(error));
    }
    drop(file);
    if let Err(error) = fs::rename(&partial, path) {
        drop(fs::remove_file(&partial));
        return Err(PluginStoreError::io("install", path)(error));
    }
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        DurableFs::os()
            .sync_directory(parent)
            .map_err(PluginStoreError::io("sync", parent))?;
    }
    Ok(())
}
