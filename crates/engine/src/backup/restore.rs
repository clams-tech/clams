#![doc = "Restores a new root from a backup file."]

use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::Path;

use clams_ledger::Generation;
use clams_storage_sqlite::api::{EngineKind, ROOT_FORMAT_VERSION, RootInfo, StorageError};

use crate::progress::{OperationProgress, ProgressObserver, ProgressStage, notify};
use crate::{
    CancellationToken, Engine, EngineError, LocalEngineFactory, Root, local::DATABASE_FILE,
};

use super::{RestoreReceipt, RestoreRequest, publication::staging_directory};

impl Engine {
    #[doc = r" Creates a new root whose database is a backup file produced by [`Engine::backup`]."]
    #[doc = r""]
    #[doc = r" The backup must open as a supported Clams store: an unsupported schema, root"]
    #[doc = r" format or file is rejected without creating anything. The root is built under"]
    #[doc = r" its exclusive creation lease in a staging directory next to the destination and"]
    #[doc = r" renamed into place only when complete. An existing destination is never"]
    #[doc = r" replaced. The database copy retains archived facts, annotations, cached rates and"]
    #[doc = r" published journals. Fresh journals can be reported immediately; restoration does not"]
    #[doc = r" process journals."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Fails if the destination exists, the backup is missing or not a supported"]
    #[doc = r" store, on cancellation, or on a storage or filesystem failure."]
    pub fn restore(
        request: &RestoreRequest,
        factory: &LocalEngineFactory,
        cancel: &CancellationToken,
        mut progress: Option<&mut dyn ProgressObserver>,
    ) -> Result<RestoreReceipt, EngineError> {
        if cancel.is_cancelled() {
            return Err(EngineError::Cancelled);
        }
        notify(
            &mut progress,
            OperationProgress::new(ProgressStage::Preparing),
        );
        let destination = if request.destination.is_absolute() {
            request.destination.clone()
        } else {
            std::env::current_dir()
                .map_err(|source| {
                    EngineError::io("resolve restore destination", &request.destination, source)
                })?
                .join(&request.destination)
        };
        if destination.exists() {
            return Err(EngineError::Io {
                action: "restore into new root",
                path: destination,
                source: io::Error::new(io::ErrorKind::AlreadyExists, "destination exists"),
            });
        }
        let info = factory.inspect_backup(&request.backup)?;
        require_supported_root(&info)?;
        if cancel.is_cancelled() {
            return Err(EngineError::Cancelled);
        }
        let staging = staging_directory(&destination, uuid::Uuid::new_v4()).map_err(|source| {
            EngineError::io("derive restore staging root", &destination, source)
        })?;
        notify(
            &mut progress,
            OperationProgress::new(ProgressStage::Restoring),
        );
        let built = build_root(&staging, &request.backup, &info, factory, cancel);
        if built.is_err() {
            drop(fs::remove_dir_all(&staging));
        }
        built?;
        publish_root(&staging, &destination, factory)?;
        let root = fs::canonicalize(&destination).map_err(|source| {
            EngineError::io("canonicalize restored root", &destination, source)
        })?;
        notify(
            &mut progress,
            OperationProgress::new(ProgressStage::Completed),
        );
        Ok(RestoreReceipt {
            root,
            root_id: info.root_id,
            data_revision: info.data_revision.0,
        })
    }
}

fn require_supported_root(info: &RootInfo) -> Result<(), EngineError> {
    if info.engine != EngineKind::Sqlite
        || info.format_version != ROOT_FORMAT_VERSION
        || info.instance_epoch != Generation(1)
    {
        return Err(StorageError::InvalidInput(
            "the backup is not a Clams v1 root database; restore it with the Clams version which wrote it"
                .to_owned(),
        )
        .into());
    }
    Ok(())
}

fn build_root(
    staging: &Path,
    backup: &Path,
    info: &RootInfo,
    factory: &LocalEngineFactory,
    cancel: &CancellationToken,
) -> Result<(), EngineError> {
    let root_uuid = uuid::Uuid::from_bytes(info.root_id.to_bytes());
    let root = Root::create_with_id(staging, root_uuid, &factory.seams().fs)?;
    let database = root.backend_path().join(DATABASE_FILE);
    copy_database(backup, &database)?;
    if cancel.is_cancelled() {
        return Err(EngineError::Cancelled);
    }
    let store = factory.open_sqlite(&root.backend_path())?;
    drop(store);
    clams_storage_sqlite::restrict_database(&database).map_err(|source| {
        EngineError::io("restrict restored database permissions", &database, source)
    })?;
    let file = OpenOptions::new()
        .write(true)
        .open(&database)
        .map_err(|source| EngineError::io("open restored database", &database, source))?;
    factory
        .seams()
        .fs
        .sync_file(&file, &database)
        .map_err(|source| EngineError::io("sync restored database", &database, source))?;
    drop(file);
    let backend = root.backend_path();
    factory
        .seams()
        .fs
        .sync_directory(&backend)
        .map_err(|source| EngineError::io("sync restored backend directory", &backend, source))
}

fn copy_database(backup: &Path, destination: &Path) -> Result<(), EngineError> {
    let mut input = File::open(backup)
        .map_err(|source| EngineError::io("open backup for restoration", backup, source))?;
    let mut options = OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut output = options.open(destination).map_err(|source| {
        EngineError::io("create private restored database", destination, source)
    })?;
    clams_storage_sqlite::restrict_database(destination).map_err(|source| {
        EngineError::io("restrict private restored database", destination, source)
    })?;
    io::copy(&mut input, &mut output)
        .map(drop)
        .map_err(|source| EngineError::io("copy backup into restored root", destination, source))
}

fn publish_root(
    staging: &Path,
    destination: &Path,
    factory: &LocalEngineFactory,
) -> Result<(), EngineError> {
    let parent = destination.parent().ok_or_else(|| {
        EngineError::io(
            "publish restored root",
            destination,
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "restore destination has no parent directory",
            ),
        )
    })?;
    if let Err(source) = factory.seams().fs.rename(staging, destination) {
        drop(fs::remove_dir_all(staging));
        return Err(EngineError::io(
            "publish restored root",
            destination,
            source,
        ));
    }
    factory
        .seams()
        .fs
        .sync_directory(parent)
        .map_err(|source| EngineError::io("sync restored root directory", parent, source))
}
