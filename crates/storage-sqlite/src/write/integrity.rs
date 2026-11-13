#![doc = r" Integrity inspection of the retained relational records."]

use super::{IntegrityReport, SqliteStorage, StorageError, map_sql_error};

impl SqliteStorage {
    #[doc = r" Checks relational/referential invariants and collection digests."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns adapter or corruption errors when the retained records or external payloads cannot be inspected consistently."]
    pub fn inspect_integrity(&self) -> Result<IntegrityReport, StorageError> {
        let view = self.read_view()?;
        let mut issues = crate::catalogue::integrity_issues(&view.connection)?;
        issues.extend(sqlite_integrity_issues(&view.connection)?);

        Ok(IntegrityReport {
            data_revision: view.root.data_revision,
            issues,
        })
    }
}

#[doc = "Runs SQLite's own integrity and foreign-key checks, reporting each failure as an issue."]
fn sqlite_integrity_issues(connection: &rusqlite::Connection) -> Result<Vec<String>, StorageError> {
    let mut issues = Vec::new();
    let integrity: String = connection
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .map_err(|error| map_sql_error("running SQLite integrity check", error))?;
    if integrity != "ok" {
        issues.push(integrity);
    }
    let foreign_key_issues: u64 = connection
        .query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |row| {
            row.get(0)
        })
        .map_err(|error| map_sql_error("running foreign-key check", error))?;
    if foreign_key_issues != 0 {
        issues.push(format!("{foreign_key_issues} foreign-key violations"));
    }
    Ok(issues)
}
