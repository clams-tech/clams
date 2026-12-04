#![doc = r" Reads of typed revisioned book settings."]

use clams_ledger::Revision;
use rusqlite::{Connection, OptionalExtension as _, params};

use super::SqliteReadView;
use crate::SqliteStorage;
use crate::api::{SettingRecord, StorageError};
use crate::codec::map_sql_error;

fn decode_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<SettingRecord> {
    Ok(SettingRecord {
        key: row.get(0)?,
        version: row.get(1)?,
        value_json: row.get(2)?,
        revision: Revision(row.get(3)?),
    })
}

fn read_one(connection: &Connection, key: &str) -> Result<Option<SettingRecord>, StorageError> {
    if key.is_empty() {
        return Err(StorageError::InvalidInput(
            "setting key must not be empty".to_owned(),
        ));
    }
    let record = connection
        .query_row(
            "SELECT key, version, value_json, revision FROM settings WHERE key = ?1",
            params![key],
            decode_row,
        )
        .optional()
        .map_err(|error| map_sql_error("reading book setting", error))?;
    if let Some(ref setting) = record {
        setting.validate()?;
    }
    Ok(record)
}

fn read_all(connection: &Connection) -> Result<Vec<SettingRecord>, StorageError> {
    let mut statement = connection
        .prepare_cached("SELECT key, version, value_json, revision FROM settings ORDER BY key")
        .map_err(|error| map_sql_error("preparing book settings read", error))?;
    let rows = statement
        .query_map([], decode_row)
        .map_err(|error| map_sql_error("querying book settings", error))?;
    let mut records = Vec::new();
    for row in rows {
        let record = row.map_err(|error| map_sql_error("reading book setting", error))?;
        record.validate()?;
        records.push(record);
    }
    Ok(records)
}

impl SqliteReadView {
    #[doc = r" Reads one stored setting by exact key from this repeatable snapshot."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects an empty key and fails on invalid stored payloads or database errors."]
    pub fn setting(&self, key: &str) -> Result<Option<SettingRecord>, StorageError> {
        read_one(&self.connection, key)
    }

    #[doc = r" Reads all stored settings ordered by key from this repeatable snapshot."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Fails on invalid stored payloads or database errors."]
    pub fn settings(&self) -> Result<Vec<SettingRecord>, StorageError> {
        read_all(&self.connection)
    }
}

impl SqliteStorage {
    #[doc = r" Reads one stored setting by exact key."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects an empty key and fails on invalid stored payloads or database errors."]
    pub fn setting(&self, key: &str) -> Result<Option<SettingRecord>, StorageError> {
        read_one(&self.connection, key)
    }

    #[doc = r" Reads all stored settings ordered by key."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Fails on invalid stored payloads or database errors."]
    pub fn settings(&self) -> Result<Vec<SettingRecord>, StorageError> {
        read_all(&self.connection)
    }
}
