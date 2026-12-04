#![doc = r" Consistent database-file backup and read-only inspection of a backup file."]

use std::path::Path;

use crate::api::{RootInfo, StorageError};

use crate::codec::map_sql_error;
use crate::{SqliteConfig, SqliteStorage, open_read_only_connection};

impl SqliteStorage {
    #[doc = r" Writes a consistent, compacted database copy with optional application credentials."]
    #[doc = r""]
    #[doc = r" The copy is produced by `VACUUM INTO` from one read transaction, so concurrent"]
    #[doc = r" writers never produce a torn backup."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Fails if `destination` already exists, is not valid UTF-8, or cannot be written."]
    #[doc = r" Excluded credentials are removed and the private copy is compacted before return,"]
    #[doc = r" so their bytes do not remain in free pages. Unix output permissions are 0600."]
    pub fn backup_to(
        &self,
        destination: &Path,
        include_credentials: bool,
    ) -> Result<(), StorageError> {
        let text = destination.to_str().ok_or_else(|| {
            StorageError::InvalidInput("backup destination is not valid UTF-8".to_owned())
        })?;
        crate::private_file::create(destination)
            .map_err(|error| StorageError::backend("reserving private database backup", error))?;
        let written = self.write_backup(text, include_credentials);
        if written.is_err() {
            std::fs::remove_file(destination)
                .map_err(|error| StorageError::backend("removing failed database backup", error))?;
        }
        written
    }

    #[doc = "Closes a staged backup after application-material edits as one standalone database file."]
    #[doc = "Callers must first drop every read view and other handle for this copy."]
    #[doc = "# Errors"]
    #[doc = "Returns a database error if checkpointing, journal-mode conversion or closing fails."]
    pub fn finish_backup_copy(self) -> Result<(), StorageError> {
        let Self {
            connection,
            readers,
            ..
        } = self;
        drop(readers);
        connection
            .execute_batch(
                "PRAGMA wal_checkpoint(TRUNCATE); PRAGMA journal_mode=DELETE; PRAGMA synchronous=FULL;",
            )
            .map_err(|error| map_sql_error("finalizing standalone database backup", error))?;
        close_copy(connection)
    }

    fn write_backup(
        &self,
        destination: &str,
        include_credentials: bool,
    ) -> Result<(), StorageError> {
        self.connection
            .execute("VACUUM INTO ?1", [destination])
            .map_err(|error| map_sql_error("writing database backup", error))?;
        let copy = rusqlite::Connection::open_with_flags(
            destination,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE,
        )
        .map_err(|error| map_sql_error("opening private database backup", error))?;
        copy.execute_batch(
            "PRAGMA foreign_keys = ON; PRAGMA journal_mode=DELETE; PRAGMA synchronous=FULL;",
        )
        .map_err(|error| map_sql_error("preparing private database backup", error))?;
        if !include_credentials {
            copy.execute_batch("DELETE FROM connection_material; VACUUM;")
                .map_err(|error| {
                    map_sql_error("excluding credentials from database backup", error)
                })?;
        }
        close_copy(copy)?;
        crate::private_file::restrict_database(Path::new(destination)).map_err(|error| {
            StorageError::backend("restricting database backup permissions", error)
        })
    }
}

fn close_copy(copy: rusqlite::Connection) -> Result<(), StorageError> {
    copy.close()
        .map_err(|(_connection, error)| map_sql_error("closing database backup", error))
}

#[doc = r" Opens `path` read-only and returns its root identity if it is a supported Clams store."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Fails for a missing, unreadable or non-SQLite file, an unsupported schema or root"]
#[doc = r" format, or malformed root state. Nothing is modified or migrated."]
pub fn inspect_database(path: &Path, config: SqliteConfig) -> Result<RootInfo, StorageError> {
    let connection = open_read_only_connection(path, config)?;
    crate::schema::validate(&connection)?;
    crate::read_root(&connection)
}
