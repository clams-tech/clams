#![doc = "Concrete SQLite engine adapter factory and database initialization checks."]

use std::path::Path;

use clams_storage_sqlite::api::{RootInfo, StorageError};
use clams_storage_sqlite::{SqliteConfig, SqliteStore};
use thiserror::Error;

use crate::seams::Seams;

pub(crate) const DATABASE_FILE: &str = "storage.sqlite3";

#[doc = r" Adapter configuration used by [`crate::Engine`]."]
#[derive(Debug, Clone, Default)]
pub struct LocalEngineFactory {
    sqlite: SqliteConfig,
    pub(crate) seams: Seams,
}

impl LocalEngineFactory {
    pub(crate) const fn sqlite_config(&self) -> SqliteConfig {
        self.sqlite
    }

    pub(crate) fn inspect_backup(&self, path: &Path) -> Result<RootInfo, LocalFactoryError> {
        let metadata = std::fs::symlink_metadata(path)
            .map_err(|source| StorageError::backend("inspect backup file", source))?;
        if !metadata.is_file() {
            return Err(LocalFactoryError::NotABackupFile(path.to_path_buf()));
        }
        clams_storage_sqlite::inspect_database(path, self.sqlite)
            .map_err(LocalFactoryError::Storage)
    }

    pub(crate) const fn seams(&self) -> &Seams {
        &self.seams
    }

    pub(crate) fn open_sqlite(&self, path: &Path) -> Result<SqliteStore, LocalFactoryError> {
        let database = path.join(DATABASE_FILE);
        if !database.is_file() {
            return Err(LocalFactoryError::MissingBackendFile(database));
        }
        SqliteStore::open(database, self.sqlite).map_err(LocalFactoryError::Storage)
    }

    #[doc = r" Only a pristine `SQLite` file in an otherwise pristine selected backend"]
    #[doc = r" can resume initialization. This is called under the exclusive root lease."]
    pub(crate) fn is_uninitialized_sqlite(path: &Path) -> Result<bool, LocalFactoryError> {
        let database = path.join(DATABASE_FILE);
        let metadata = match std::fs::symlink_metadata(&database) {
            Ok(metadata) => Some(metadata),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => {
                return Err(
                    StorageError::backend("inspect incomplete SQLite backend", error).into(),
                );
            }
        };
        if let Some(metadata) = metadata {
            if !metadata.is_file() || metadata.file_type().is_symlink() {
                return Err(StorageError::Corruption(
                    "SQLite backend is not a regular file".to_owned(),
                )
                .into());
            }
            if !clams_storage_sqlite::is_pristine_sqlite_file(&database)? {
                return Ok(false);
            }
        }

        for entry in std::fs::read_dir(path).map_err(|error| {
            StorageError::backend("inspect uninitialized backend directory", error)
        })? {
            let entry = entry.map_err(|error| {
                StorageError::backend("inspect uninitialized backend entry", error)
            })?;
            let kind = entry.file_type().map_err(|error| {
                StorageError::backend("inspect uninitialized backend entry type", error)
            })?;
            if !kind.is_file()
                || !matches!(
                    entry.file_name().to_str(),
                    Some("storage.sqlite3" | "storage.sqlite3-wal" | "storage.sqlite3-shm")
                )
            {
                return Err(StorageError::Corruption(
                    "uninitialized backend contains unknown files".to_owned(),
                )
                .into());
            }
        }
        Ok(true)
    }

    pub(crate) fn create_sqlite(
        &self,
        path: &Path,
        root: &RootInfo,
    ) -> Result<SqliteStore, LocalFactoryError> {
        let bitcoin = clams_storage_sqlite::api::catalogue::AssetDefinition::bitcoin()?;
        let accounts = clams_storage_sqlite::api::catalogue::AccountDefinition::standard_chart(
            clams_chart::StandardChartVersion::V1,
        )?;
        SqliteStore::create_with_info(
            path.join(DATABASE_FILE),
            root,
            self.sqlite,
            &[bitcoin],
            &accounts,
        )
        .map_err(LocalFactoryError::Storage)
    }
}

#[doc = r" Concrete adapter creation/opening failure."]
#[non_exhaustive]
#[derive(Debug, Error)]
pub enum LocalFactoryError {
    #[doc = r" An existing root selected a backend file which is absent."]
    #[error("selected backend file is missing: {0}")]
    MissingBackendFile(std::path::PathBuf),
    #[doc = r" The backup path is not a regular file."]
    #[error("backup path is not a regular file: {0}")]
    NotABackupFile(std::path::PathBuf),
    #[doc = r" Concrete adapter rejected the root or physical files."]
    #[error(transparent)]
    Storage(#[from] StorageError),
}

