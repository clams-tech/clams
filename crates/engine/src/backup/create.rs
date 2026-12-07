#![doc = "Writes a consistent compacted backup copy of the root database."]

use std::fs::{self, OpenOptions};
use std::io;
use std::sync::Arc;

use crate::progress::{OperationProgress, ProgressObserver, ProgressStage, notify};
use crate::{CancellationToken, Engine, EngineError};
use clams_storage_sqlite::api::RootInfo;
use clams_storage_sqlite::{SqliteConfig, SqliteStore};

use super::{BackupReceipt, BackupRequest, publication::staging_directory};

impl Engine {
    #[doc = r" Writes a consistent, compacted copy of the root database to a new file."]
    #[doc = r""]
    #[doc = r" The copy is written to a temporary name in the destination directory, made"]
    #[doc = r" durable, and renamed into place, so the destination never holds a partial"]
    #[doc = r" backup. Statement files and archive tables travel in the database file."]
    #[doc = r" Credentials are omitted unless explicitly requested; inclusion validates the"]
    #[doc = r" staged copy offline and captures current configured RPC cookies without changing the source book."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Fails if the destination exists or lies inside the root, if the root keeps"]
    #[doc = r" payloads outside the database, on cancellation, or on a storage or filesystem failure."]
    pub fn backup(
        &self,
        request: &BackupRequest,
        cancel: &CancellationToken,
        mut progress: Option<&mut dyn ProgressObserver>,
    ) -> Result<BackupReceipt, EngineError> {
        if cancel.is_cancelled() {
            return Err(EngineError::Cancelled);
        }
        notify(
            &mut progress,
            OperationProgress::new(ProgressStage::Preparing),
        );
        let destination =
            crate::paths::validate_output_destination(self.root.path(), &request.destination)
                .map_err(|source| {
                    EngineError::io("validate backup destination", &request.destination, source)
                })?;
        if destination.exists() {
            return Err(EngineError::Io {
                action: "create backup",
                path: destination,
                source: io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    "backup destination exists; choose a new file name",
                ),
            });
        }
        let staging = staging_directory(&destination, uuid::Uuid::new_v4()).map_err(|source| {
            EngineError::io("derive backup staging file", &request.destination, source)
        })?;
        notify(
            &mut progress,
            OperationProgress::new(ProgressStage::BackingUp),
        );
        let published =
            self.write_backup_file(&staging, &destination, request.include_credentials, cancel);
        if published.is_err() {
            drop(fs::remove_file(&staging));
        }
        let root = published?;
        notify(
            &mut progress,
            OperationProgress::new(ProgressStage::Completed),
        );
        Ok(BackupReceipt {
            destination,
            root_id: root.root_id,
            data_revision: root.data_revision.0,
        })
    }

    fn write_backup_file(
        &self,
        staging: &std::path::Path,
        destination: &std::path::Path,
        include_credentials: bool,
        cancel: &CancellationToken,
    ) -> Result<RootInfo, EngineError> {
        if cancel.is_cancelled() {
            return Err(EngineError::Cancelled);
        }
        self.store.backup_to(staging, include_credentials)?;
        if cancel.is_cancelled() {
            return Err(EngineError::Cancelled);
        }
        let root = if include_credentials {
            self.include_backup_credentials(staging)?
        } else {
            clams_storage_sqlite::inspect_database(staging, SqliteConfig::default())?
        };
        clams_storage_sqlite::restrict_database(staging).map_err(|source| {
            EngineError::io("restrict backup staging permissions", staging, source)
        })?;
        let file = OpenOptions::new()
            .write(true)
            .open(staging)
            .map_err(|source| EngineError::io("open backup staging file", staging, source))?;
        self.seams
            .fs
            .sync_file(&file, staging)
            .map_err(|source| EngineError::io("sync backup staging file", staging, source))?;
        drop(file);
        if cancel.is_cancelled() {
            return Err(EngineError::Cancelled);
        }
        self.seams
            .fs
            .rename(staging, destination)
            .map_err(|source| EngineError::io("publish backup", destination, source))?;
        let parent = destination.parent().ok_or_else(|| {
            EngineError::io(
                "sync backup directory",
                destination,
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "backup has no parent directory",
                ),
            )
        })?;
        self.seams
            .fs
            .sync_directory(parent)
            .map_err(|source| EngineError::io("sync backup directory", parent, source))?;
        Ok(root)
    }

    fn include_backup_credentials(
        &self,
        staging: &std::path::Path,
    ) -> Result<RootInfo, EngineError> {
        let mut staged = Engine {
            root: Arc::clone(&self.root),
            store: SqliteStore::open(staging, SqliteConfig::default())?,
            sqlite: SqliteConfig::default(),
            seams: self.seams.clone(),
            stale_policy: crate::StalePolicy::Reject,
        };
        staged.prepare_backup_credentials()?;
        let info = staged.root_info()?;
        staged.store.finish_backup_copy()?;
        Ok(info)
    }
}
