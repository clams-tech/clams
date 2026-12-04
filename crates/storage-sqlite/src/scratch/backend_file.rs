#![doc = "Direct access to a backend `SQLite` file for initialization probes and fixture setup."]

use std::path::Path;

use rusqlite::{Connection, OpenFlags};

use super::ScratchError;

#[doc = "One open `SQLite` file inspected without the storage schema layer."]
pub(crate) struct BackendFile {
    connection: Connection,
}

impl BackendFile {
    #[doc = "Opens an existing file read-only.\n\n# Errors\n\nReturns a database failure."]
    pub(crate) fn open_read_only(path: &Path) -> Result<Self, ScratchError> {
        Ok(Self {
            connection: Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?,
        })
    }

    #[doc = "Whether the file has no schema objects, no user or application version, and at most one page.\n\n# Errors\n\nReturns a database failure."]
    pub(crate) fn is_pristine(&self) -> Result<bool, ScratchError> {
        Ok(self.connection.query_row(
            "SELECT NOT EXISTS(SELECT 1 FROM sqlite_schema) AND (SELECT user_version FROM pragma_user_version)=0 AND (SELECT application_id FROM pragma_application_id)=0 AND (SELECT page_count FROM pragma_page_count)<=1 AND (SELECT freelist_count FROM pragma_freelist_count)=0",
            [],
            |row| row.get(0),
        )?)
    }

    #[doc = "Whether `SQLite`'s quick integrity check reports no problem.\n\n# Errors\n\nReturns a database failure."]
    pub(crate) fn passes_quick_check(&self) -> Result<bool, ScratchError> {
        let verdict: String = self
            .connection
            .query_row("PRAGMA quick_check", [], |row| row.get(0))?;
        Ok(verdict == "ok")
    }
}
