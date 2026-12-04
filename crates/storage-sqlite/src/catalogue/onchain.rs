#![doc = r" Writes of on-chain source definitions."]

use super::{
    Connection, DELETED_REVISION, OptionalExtension, StorageError, Transaction, invalid,
    map_sql_error, next_revision, onchain_source, onchain_source_blob, rows::write_onchain_source,
};
use crate::api::catalogue::{OnchainSourceDefinition, OnchainSourceRecord};
use clams_ledger::OnchainSourceId;
use rusqlite::params;

pub(super) fn put(
    tx: &Transaction<'_>,
    definition: &OnchainSourceDefinition,
) -> Result<(), StorageError> {
    definition.validate()?;
    let existing = onchain_source(tx, definition.id)?.map(|v| v.revision);
    reject_retired(tx, definition.id)?;
    reject_duplicate(tx, definition)?;
    write(
        tx,
        &OnchainSourceRecord {
            definition: definition.clone(),
            revision: next_revision(existing.unwrap_or_default())?,
        },
    )
}

pub(super) fn delete(tx: &Transaction<'_>, id: OnchainSourceId) -> Result<(), StorageError> {
    let removed = tx
        .execute(
            &format!(
                "UPDATE catalogue_onchain_sources SET deleted_revision={DELETED_REVISION} WHERE id=?1 AND deleted_revision IS NULL"
            ),
            params![onchain_source_blob(id)],
        )
        .map_err(|e| map_sql_error("deleting onchain source", e))?;
    if removed == 0 {
        return Err(invalid("onchain source was not found"));
    }
    crate::connection_material::source_changed(tx, id, None)
}

fn write(tx: &Transaction<'_>, record: &OnchainSourceRecord) -> Result<(), StorageError> {
    record.validate()?;
    reject_retired(tx, record.definition.id)?;
    let previous = onchain_source(tx, record.definition.id)?;
    write_onchain_source(tx, record)?;
    crate::connection_material::source_changed(
        tx,
        record.definition.id,
        previous
            .is_some_and(|previous| previous.definition.settings == record.definition.settings)
            .then_some(record.revision),
    )
}

pub(super) fn retired(db: &Connection, id: OnchainSourceId) -> Result<bool, StorageError> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM catalogue_onchain_sources WHERE id=?1 AND deleted_revision IS NOT NULL)",
        params![onchain_source_blob(id)],
        |row| row.get(0),
    )
    .map_err(|e| map_sql_error("checking retired onchain source identity", e))
}

fn reject_retired(db: &Connection, id: OnchainSourceId) -> Result<(), StorageError> {
    if retired(db, id)? {
        return Err(invalid("onchain source identity has been retired"));
    }
    Ok(())
}

fn reject_duplicate(
    tx: &Transaction<'_>,
    definition: &OnchainSourceDefinition,
) -> Result<(), StorageError> {
    let id = onchain_source_blob(definition.id);
    let label_taken: bool = tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM catalogue_onchain_sources WHERE label=?1 AND id!=?2 AND deleted_revision IS NULL)",
            params![definition.label, id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| map_sql_error("checking onchain source label", e))?
        .unwrap_or(false);
    if label_taken {
        return Err(invalid("onchain source label is already in use"));
    }
    let target_taken: bool = tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM catalogue_onchain_sources WHERE kind=?1 AND target=?2 AND id!=?3 AND deleted_revision IS NULL)",
            params![
                definition.settings.kind().as_str(),
                definition.settings.target(),
                id
            ],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| map_sql_error("checking onchain source target", e))?
        .unwrap_or(false);
    if target_taken {
        return Err(invalid(
            "onchain source kind and target pair is already in use",
        ));
    }
    Ok(())
}
