#![doc = "Atomically writes typed book settings and optional reporting-currency catalogue edits."]

use std::collections::BTreeSet;

use clams_ledger::Revision;
use rusqlite::{OptionalExtension as _, params};

use crate::api::{ConflictKind, SettingRecord, StorageError, catalogue::CatalogueChangeSet};
use crate::codec::map_sql_error;
use crate::{SqliteStorage, read_root};

impl SqliteStorage {
    #[doc = "Commits reporting-currency catalogue edits and typed settings together."]
    #[doc = "Enforces optimistic revision matching (`SettingRecord::revision == current + 1`, or `1` when absent)."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects invalid catalogue or setting payloads, duplicate keys, or revision conflicts without committing."]
    pub fn apply_settings(
        &mut self,
        catalogue: Option<&CatalogueChangeSet>,
        settings: &[SettingRecord],
    ) -> Result<Revision, StorageError> {
        if let Some(changes) = catalogue {
            changes.validate()?;
        }
        validate_settings(settings)?;
        let tx = super::begin_write(&mut self.connection, "updating settings")?;
        let mut revision = read_root(&tx)?.data_revision;
        if let Some(changes) = catalogue {
            revision = crate::catalogue::stage_catalogue(&tx, changes)?;
        }
        if !settings.is_empty() {
            revision = stage_settings(&tx, settings)?;
        }
        tx.commit()
            .map_err(|error| map_sql_error("committing settings", error))?;
        Ok(revision)
    }

    #[doc = "Writes or updates one typed book setting with optimistic revision checking."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects invalid setting payloads, revision conflicts, or database failures."]
    pub fn put_setting(&mut self, setting: &SettingRecord) -> Result<Revision, StorageError> {
        self.apply_settings(None, std::slice::from_ref(setting))
    }

    #[doc = "Deletes one typed book setting when its stored revision matches `expected_revision`."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns a setting-revision conflict if the key is absent or at a different revision."]
    pub fn delete_setting(
        &mut self,
        key: &str,
        expected_revision: Revision,
    ) -> Result<Revision, StorageError> {
        if key.is_empty() {
            return Err(StorageError::InvalidInput(
                "setting key must not be empty".to_owned(),
            ));
        }
        let tx = super::begin_write(&mut self.connection, "deleting setting")?;
        let current = current_revision(&tx, key)?;
        if current != Some(expected_revision.0) {
            return Err(StorageError::Conflict {
                kind: ConflictKind::SettingRevision,
                expected: Some(expected_revision.0),
                actual: current,
            });
        }
        tx.execute("DELETE FROM settings WHERE key = ?1", params![key])
            .map_err(|error| map_sql_error("deleting setting", error))?;
        let revision = super::bump_revision(&tx)?;
        tx.commit()
            .map_err(|error| map_sql_error("committing setting deletion", error))?;
        Ok(revision)
    }
}

fn validate_settings(settings: &[SettingRecord]) -> Result<(), StorageError> {
    let mut keys = BTreeSet::new();
    for setting in settings {
        setting.validate()?;
        if !keys.insert(setting.key.as_str()) {
            return Err(StorageError::InvalidInput(format!(
                "duplicate setting key {}",
                setting.key
            )));
        }
    }
    Ok(())
}

fn current_revision(
    transaction: &rusqlite::Transaction<'_>,
    key: &str,
) -> Result<Option<u64>, StorageError> {
    transaction
        .query_row(
            "SELECT revision FROM settings WHERE key = ?1",
            params![key],
            |row| row.get(0),
        )
        .optional()
        .map_err(|error| map_sql_error("reading setting revision", error))
}

fn stage_settings(
    transaction: &rusqlite::Transaction<'_>,
    settings: &[SettingRecord],
) -> Result<Revision, StorageError> {
    let revision = super::bump_revision(transaction)?;
    let mut upsert = transaction
        .prepare_cached(
            "INSERT INTO settings(key, version, value_json, revision) VALUES(?1, ?2, ?3, ?4) \
             ON CONFLICT(key) DO UPDATE SET version = excluded.version, value_json = excluded.value_json, revision = excluded.revision",
        )
        .map_err(|error| map_sql_error("preparing setting write", error))?;
    for setting in settings {
        let current = current_revision(transaction, &setting.key)?;
        let prior = setting.revision.0.saturating_sub(1);
        let expected = (prior > 0).then_some(prior);
        if current != expected {
            return Err(StorageError::Conflict {
                kind: ConflictKind::SettingRevision,
                expected,
                actual: current,
            });
        }
        upsert
            .execute(params![
                setting.key,
                setting.version,
                setting.value_json,
                super::to_sql_u64(setting.revision.0, "setting revision")?,
            ])
            .map_err(|error| map_sql_error("writing setting", error))?;
    }
    Ok(revision)
}
