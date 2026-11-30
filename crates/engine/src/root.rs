#![doc = "Local root manifest, root-open lock and lease handling for an engine root directory."]

use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use crate::seams::DurableFs;
use fs4::FileExt;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

const MANIFEST_FILE: &str = "root.toml";
const ROOT_LOCK_FILE: &str = ".root-open.lock";
const MANIFEST_VERSION: u32 = 1;
const MAX_MANIFEST_BYTES: u64 = 64 * 1024;

mod model;
mod persistence;
pub use model::{EngineKind, RootError, RootManifest, RootMode};
use persistence::{
    acquire_lease, canonicalize_directory, open_lock_file, read_manifest, write_manifest,
};
pub(crate) use persistence::{backend_directory, sync_directory};

#[doc = r" An opened root whose OS lease remains held for this value's lifetime."]
#[derive(Debug)]
pub struct Root {
    path: PathBuf,
    manifest: RootManifest,
    lock: File,
    mode: RootMode,
}

impl Root {
    #[doc = r" Checks whether a root-manifest directory entry exists at `path`."]
    #[doc = r""]
    #[doc = r" This probe inspects only the `root.toml` directory entry. It does not read"]
    #[doc = r" or parse its contents, canonicalize the root, acquire a lease, or create"]
    #[doc = r" files. A manifest symlink, including a dangling symlink, counts as present."]
    #[doc = r" Returns `Ok(false)` only when the manifest entry is missing; other filesystem"]
    #[doc = r" errors remain distinguishable through `Err`."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns an I/O error when the manifest entry cannot be inspected for a reason"]
    #[doc = r" other than being absent."]
    pub fn has_manifest(path: &Path) -> io::Result<bool> {
        match fs::symlink_metadata(path.join(MANIFEST_FILE)) {
            Ok(_) => Ok(true),
            Err(error) if error.kind() == io::ErrorKind::NotFound => match fs::metadata(path) {
                Ok(metadata) if !metadata.is_dir() => Err(io::Error::new(
                    io::ErrorKind::NotADirectory,
                    "root path is not a directory",
                )),
                Ok(_) => Ok(false),
                Err(parent_error) if parent_error.kind() == io::ErrorKind::NotFound => Ok(false),
                Err(parent_error) => Err(parent_error),
            },
            Err(error) => Err(error),
        }
    }

    #[doc = r" Creates a root and acquires its normal shared open lease."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns an error when the directory cannot be created or durably initialized,"]
    #[doc = r" or when another process is already creating or maintaining the same root."]
    pub fn create(path: &Path) -> Result<Self, RootError> {
        Self::create_with_fs(path, &DurableFs::os())
    }

    pub(crate) fn create_with_fs(path: &Path, fs: &DurableFs) -> Result<Self, RootError> {
        Self::create_with_id(path, Uuid::new_v4(), fs)
    }

    pub(crate) fn create_with_id(
        path: &Path,
        root_id: Uuid,
        durable: &DurableFs,
    ) -> Result<Self, RootError> {
        fs::create_dir_all(path).map_err(|source| RootError::Io {
            action: "create root directory",
            path: path.to_path_buf(),
            source,
        })?;
        let path = canonicalize_directory(path)?;
        let manifest_path = path.join(MANIFEST_FILE);
        if manifest_path.exists() {
            return Err(RootError::AlreadyExists(path));
        }
        let lock_path = path.join(ROOT_LOCK_FILE);
        let lock = open_lock_file(&lock_path)?;
        acquire_lease(&lock, RootMode::Exclusive, &path)?;

        if manifest_path.exists() {
            return Err(RootError::AlreadyExists(path));
        }

        let backend_generation = 1;
        let backend_directory = backend_directory(backend_generation);
        let backend_path = path.join(&backend_directory);
        if backend_path.exists() {
            let metadata = fs::symlink_metadata(&backend_path).map_err(|source| RootError::Io {
                action: "inspect incomplete backend directory",
                path: backend_path.clone(),
                source,
            })?;
            let empty = metadata.file_type().is_dir()
                && !metadata.file_type().is_symlink()
                && fs::read_dir(&backend_path)
                    .map_err(|source| RootError::Io {
                        action: "scan incomplete backend directory",
                        path: backend_path.clone(),
                        source,
                    })?
                    .next()
                    .is_none();
            if !empty {
                return Err(RootError::UnsafeIncompleteBackend(backend_path));
            }
        } else {
            fs::create_dir(&backend_path).map_err(|source| RootError::Io {
                action: "create backend directory",
                path: backend_path,
                source,
            })?;
        }
        sync_directory(&path)?;

        let manifest = RootManifest {
            format_version: MANIFEST_VERSION,
            root_id,
            engine: EngineKind::Sqlite,
            backend_generation,
            backend_directory,
        };
        write_manifest(&path, &manifest, durable)?;
        FileExt::unlock(&lock).map_err(|source| RootError::Io {
            action: "release creation lease",
            path: lock_path,
            source,
        })?;
        acquire_lease(&lock, RootMode::Shared, &path)?;

        Ok(Self {
            path,
            manifest,
            lock,
            mode: RootMode::Shared,
        })
    }

    #[doc = r" Opens an existing root and acquires an OS-backed process lease."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns an error if the path or manifest is invalid, the format is unknown,"]
    #[doc = r" the selected backend directory is absent, or the requested lease is busy."]
    pub fn open(path: &Path, mode: RootMode) -> Result<Self, RootError> {
        let path = canonicalize_directory(path)?;
        read_manifest(&path)?;
        let lock_path = path.join(ROOT_LOCK_FILE);
        let lock = open_lock_file(&lock_path)?;
        acquire_lease(&lock, mode, &path)?;

        let manifest = read_manifest(&path)?;
        let backend_path = path.join(&manifest.backend_directory);
        if !backend_path.is_dir() {
            return Err(RootError::MissingBackend(backend_path));
        }
        let metadata = fs::symlink_metadata(&backend_path).map_err(|source| RootError::Io {
            action: "inspect selected backend directory",
            path: backend_path.clone(),
            source,
        })?;
        if metadata.file_type().is_symlink() {
            return Err(RootError::InvalidBackendDirectory(
                manifest.backend_directory,
            ));
        }
        Ok(Self {
            path,
            manifest,
            lock,
            mode,
        })
    }

    #[doc = r" Returns the canonical root path."]
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    #[doc = r" Returns the durable root manifest."]
    #[must_use]
    pub const fn manifest(&self) -> &RootManifest {
        &self.manifest
    }

    #[doc = r" Returns the canonical path to the selected backend generation."]
    #[must_use]
    pub fn backend_path(&self) -> PathBuf {
        self.path.join(&self.manifest.backend_directory)
    }

    #[doc = r" Returns the held lease mode."]
    #[must_use]
    pub const fn mode(&self) -> RootMode {
        self.mode
    }
}

impl Drop for Root {
    fn drop(&mut self) {
        drop(FileExt::unlock(&self.lock));
    }
}

