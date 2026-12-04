#![doc = r" Connection configuration writes and connection-state lookups."]

use super::{
    Connection, ConnectionConfigurationRecord, ConnectionId, ConnectionKind, Generation,
    OptionalExtension, StorageError, Transaction, connection_blob, encode, map_sql_error, params,
};

#[doc = " Checks the retained identity, including inactive connections, without granting authority."]
#[doc = " Callers preserve their own context when mapping a backend failure."]
pub(crate) fn retained_connection_exists(
    db: &Connection,
    id: ConnectionId,
) -> rusqlite::Result<bool> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM connections WHERE id=?1)",
        [connection_blob(id)],
        |row| row.get(0),
    )
}

pub(super) fn active_connection(db: &Connection, id: ConnectionId) -> Result<(), StorageError> {
    let active: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM connections WHERE id=?1 AND state=1)",
            params![connection_blob(id)],
            |r| r.get(0),
        )
        .map_err(|e| map_sql_error("checking catalogue connection", e))?;
    if !active {
        return Err(StorageError::MissingDependency(
            "active catalogue connection".into(),
        ));
    }
    Ok(())
}
pub(super) fn connection_kind(
    db: &Connection,
    id: ConnectionId,
) -> Result<ConnectionKind, StorageError> {
    let kind: Option<String> = db
        .query_row(
            "SELECT kind FROM connections WHERE id=?1",
            params![connection_blob(id)],
            |row| row.get(0),
        )
        .optional()
        .map_err(|error| map_sql_error("reading catalogue connection kind", error))?;
    kind.ok_or_else(|| StorageError::MissingDependency("catalogue connection".into()))?
        .parse()
}

pub(crate) fn active_connection_identity(
    db: &Connection,
    id: ConnectionId,
) -> Result<(ConnectionKind, Generation), StorageError> {
    let row: Option<(String, u64)> = db
        .query_row(
            "SELECT kind,generation FROM connections WHERE id=?1 AND state=1",
            params![connection_blob(id)],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(|error| map_sql_error("reading active catalogue connection", error))?;
    let (kind, generation) =
        row.ok_or_else(|| StorageError::MissingDependency("active catalogue connection".into()))?;
    Ok((kind.parse()?, Generation(generation)))
}
pub(crate) fn write_configuration(
    tx: &Transaction<'_>,
    record: &ConnectionConfigurationRecord,
) -> Result<(), StorageError> {
    record.validate()?;
    super::live_configurations::require_label_free(tx, &record.configuration)?;
    tx.execute("INSERT INTO catalogue_connection_configurations(id,revision,record_json) VALUES(?1,?2,?3) ON CONFLICT(id) DO UPDATE SET revision=excluded.revision,record_json=excluded.record_json,deleted_revision=NULL",params![connection_blob(record.configuration.connection_id),record.revision.0,encode(record)?]).map_err(|e|map_sql_error("writing connection configuration",e))?;
    tx.execute(
        "UPDATE connections SET config_reference=?2 WHERE id=?1",
        params![
            connection_blob(record.configuration.connection_id),
            record.configuration.config_reference
        ],
    )
    .map_err(|e| map_sql_error("updating connection config reference", e))?;
    Ok(())
}

impl crate::SqliteStorage {
    #[doc = "Renames an active connection atomically, retaining its settings and journal configuration revision."]
    #[doc = "Returns whether the label changed; the current label writes nothing."]
    #[doc = "# Errors"]
    #[doc = "Rejects missing or inactive connections, invalid labels and a label another live connection holds; returns storage failures."]
    pub fn rename_connection(
        &mut self,
        id: ConnectionId,
        label: &str,
    ) -> Result<bool, StorageError> {
        let tx = crate::write::begin_write(&mut self.connection, "renaming connection")?;
        let changed = apply_rename(&tx, id, label)?;
        if changed {
            crate::write::bump_revision(&tx)?;
            crate::write::commit_traced(tx, 1)
                .map_err(|error| map_sql_error("committing connection label", error))?;
        }
        Ok(changed)
    }

    #[doc = "Validates renaming an active connection without committing any change."]
    #[doc = "Returns whether the label would change."]
    #[doc = "# Errors"]
    #[doc = "Rejects missing or inactive connections, invalid labels and a label another live connection holds; returns storage failures."]
    pub fn preview_rename_connection(
        &mut self,
        id: ConnectionId,
        label: &str,
    ) -> Result<bool, StorageError> {
        let tx = crate::write::begin_write(&mut self.connection, "previewing connection rename")?;
        let changed = apply_rename(&tx, id, label)?;
        drop(tx);
        Ok(changed)
    }
}

fn apply_rename(
    tx: &rusqlite::Transaction<'_>,
    id: ConnectionId,
    label: &str,
) -> Result<bool, StorageError> {
    active_connection(tx, id)?;
    let mut record = super::configuration(tx, id)?.ok_or_else(|| {
        StorageError::MissingDependency("connection display configuration".into())
    })?;
    if record.configuration.label == label {
        return Ok(false);
    }
    label.clone_into(&mut record.configuration.label);
    write_configuration(tx, &record)?;
    Ok(true)
}
