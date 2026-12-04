#![doc = "Root directory canonicalization, lock file handling and lease acquisition."]

use super::{
    DurableFs, File, FileExt, MANIFEST_FILE, MANIFEST_VERSION, MAX_MANIFEST_BYTES, OpenOptions,
    Path, PathBuf, Read, RootError, RootManifest, RootMode, Write, fs, io,
};

pub(crate) fn backend_directory(generation: u64) -> String {
    format!("backend-sqlite-{generation:08}")
}

pub(super) fn canonicalize_directory(path: &Path) -> Result<PathBuf, RootError> {
    if !path.is_dir() {
        return Err(RootError::Missing(path.to_path_buf()));
    }
    fs::canonicalize(path).map_err(|source| RootError::Io {
        action: "canonicalize root directory",
        path: path.to_path_buf(),
        source,
    })
}

pub(super) fn open_lock_file(path: &Path) -> Result<File, RootError> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(|source| RootError::Io {
            action: "open root lease file",
            path: path.to_path_buf(),
            source,
        })
}

pub(super) fn acquire_lease(file: &File, mode: RootMode, root: &Path) -> Result<(), RootError> {
    match mode {
        RootMode::Shared => FileExt::try_lock_shared(file),
        RootMode::Exclusive => FileExt::try_lock(file),
    }
    .map_err(|source| match source {
        fs4::TryLockError::WouldBlock => RootError::Busy(root.to_path_buf()),
        fs4::TryLockError::Error(source) => RootError::Io {
            action: "acquire root lease",
            path: root.to_path_buf(),
            source,
        },
    })
}

pub(super) fn read_manifest(root: &Path) -> Result<RootManifest, RootError> {
    read_manifest_file(&root.join(MANIFEST_FILE))
}

pub(super) fn read_manifest_file(path: &Path) -> Result<RootManifest, RootError> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(source) if source.kind() == io::ErrorKind::NotFound => {
            return Err(RootError::MissingManifest(path.to_path_buf()));
        }
        Err(source) => {
            return Err(RootError::Io {
                action: "read root manifest",
                path: path.to_path_buf(),
                source,
            });
        }
    };
    let mut bytes = Vec::new();
    file.take(MAX_MANIFEST_BYTES.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|source| RootError::Io {
            action: "read root manifest",
            path: path.to_path_buf(),
            source,
        })?;
    let actual = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
    if actual > MAX_MANIFEST_BYTES {
        return Err(RootError::ManifestTooLarge {
            path: path.to_path_buf(),
            maximum: MAX_MANIFEST_BYTES,
            actual,
        });
    }
    let manifest: RootManifest =
        toml::from_slice(&bytes).map_err(|source| RootError::Manifest {
            path: path.to_path_buf(),
            reason: source.to_string(),
        })?;
    if manifest.format_version != MANIFEST_VERSION {
        return Err(RootError::UnsupportedManifestVersion {
            found: manifest.format_version,
            expected: MANIFEST_VERSION,
        });
    }
    validate_backend_directory(&manifest.backend_directory)?;
    Ok(manifest)
}

pub(super) fn validate_backend_directory(value: &str) -> Result<(), RootError> {
    let path = Path::new(value);
    if value.is_empty()
        || path.is_absolute()
        || path.components().count() != 1
        || value == "."
        || value == ".."
    {
        return Err(RootError::InvalidBackendDirectory(value.to_owned()));
    }
    Ok(())
}

pub(super) fn write_manifest(
    root: &Path,
    manifest: &RootManifest,
    durable: &DurableFs,
) -> Result<(), RootError> {
    let bytes = toml::to_string_pretty(manifest)
        .map_err(|error| RootError::Encode(error.to_string()))?
        .into_bytes();
    let path = root.join(MANIFEST_FILE);
    let temporary = root.join(format!(".{MANIFEST_FILE}.new"));
    if temporary.exists() {
        fs::remove_file(&temporary).map_err(|source| RootError::Io {
            action: "remove abandoned temporary root manifest",
            path: temporary.clone(),
            source,
        })?;
        sync_directory(root)?;
    }
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .map_err(|source| RootError::Io {
            action: "create temporary root manifest",
            path: temporary.clone(),
            source,
        })?;
    let written: io::Result<()> = (|| {
        file.write_all(&bytes)?;
        file.sync_all()
    })();
    drop(file);
    let result = written.and_then(|()| durable.rename(&temporary, &path));
    if let Err(source) = result {
        drop(fs::remove_file(&temporary));
        return Err(RootError::Io {
            action: "publish root manifest",
            path,
            source,
        });
    }
    durable
        .sync_directory(root)
        .map_err(|sync_error| RootError::ManifestPublicationUncertain {
            path: root.to_path_buf(),
            sync_error,
        })
}

pub(crate) fn sync_directory(path: &Path) -> Result<(), RootError> {
    DurableFs::os()
        .sync_directory(path)
        .map_err(|source| RootError::Io {
            action: "synchronize directory",
            path: path.to_path_buf(),
            source,
        })
}
