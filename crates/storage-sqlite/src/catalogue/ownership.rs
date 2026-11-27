#![doc = r" Connection ownership of catalogue metadata and configuration writes."]

use super::{
    Connection, ConnectionConfigurationRecord, ConnectionId, ConnectionKind, Generation,
    MAX_METADATA_OWNERS, MetadataOwnership, MetadataTarget, OptionalExtension, Revision,
    StorageError, Transaction, connection_blob, decode_connection, encode, invalid, map_sql_error,
    params,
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
    tx.execute("INSERT INTO catalogue_connection_configurations(id,revision,record_json) VALUES(?1,?2,?3) ON CONFLICT(id) DO UPDATE SET revision=excluded.revision,record_json=excluded.record_json,deleted_at=NULL",params![connection_blob(record.configuration.connection_id),record.revision.0,encode(record)?]).map_err(|e|map_sql_error("writing connection configuration",e))?;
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

#[doc = " The typed key of a metadata target: its kind code (1 object, 2 event) and identity."]
fn target_parts(target: &MetadataTarget) -> Result<(i64, &str), StorageError> {
    let (kind, id) = match target {
        MetadataTarget::Object(id) => (1, id.as_str()),
        MetadataTarget::Event(id) => (2, id.as_str()),
    };
    if id.is_empty() || id.len() > 1024 {
        return Err(invalid("invalid metadata target"));
    }
    Ok((kind, id))
}
pub(super) fn ownership(
    db: &Connection,
    target: &MetadataTarget,
) -> Result<Option<MetadataOwnership>, StorageError> {
    let (kind, id) = target_parts(target)?;
    let revision = db
        .query_row(
            "SELECT revision FROM metadata_ownership WHERE target_kind=?1 AND target_id=?2",
            params![kind, id],
            |r| r.get::<_, u64>(0),
        )
        .optional()
        .map_err(|e| map_sql_error("reading metadata ownership", e))?;
    let Some(revision) = revision else {
        return Ok(None);
    };
    let mut stmt = db
        .prepare(
            "SELECT connection_id FROM metadata_owners WHERE target_kind=?1 AND target_id=?2 ORDER BY connection_id LIMIT ?3",
        )
        .map_err(|e| map_sql_error("reading metadata owners", e))?;
    let owners = stmt
        .query_map(params![kind, id, MAX_METADATA_OWNERS + 1], |r| {
            r.get::<_, Vec<u8>>(0)
        })
        .map_err(|e| map_sql_error("querying metadata owners", e))?
        .map(|row| {
            decode_connection(&row.map_err(|e| map_sql_error("decoding metadata owner", e))?)
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut record = MetadataOwnership {
        target: target.clone(),
        revision: Revision(revision),
        owners,
    };
    record.owners.sort();
    record.validate()?;
    Ok(Some(record))
}
pub(super) fn write_ownership(
    tx: &Transaction<'_>,
    record: &MetadataOwnership,
) -> Result<(), StorageError> {
    record.validate()?;
    let (kind, id) = target_parts(&record.target)?;
    let target_exists: bool = tx
        .query_row(
            if kind == 1 {
                "SELECT EXISTS(SELECT 1 FROM metadata WHERE id=?1)"
            } else {
                "SELECT EXISTS(SELECT 1 FROM event_metadata WHERE event_id=?1)"
            },
            params![id],
            |r| r.get(0),
        )
        .map_err(|e| map_sql_error("checking metadata target", e))?;
    if !target_exists {
        return Err(StorageError::MissingDependency(
            "owned metadata target".into(),
        ));
    }
    let old = ownership(tx, &record.target)?
        .map(|v| v.owners)
        .unwrap_or_default();
    tx.execute(
        "INSERT INTO metadata_ownership(target_kind,target_id,revision) VALUES(?1,?2,?3) ON CONFLICT(target_kind,target_id) DO UPDATE SET revision=excluded.revision",
        params![kind, id, record.revision.0],
    )
    .map_err(|e| map_sql_error("writing ownership header", e))?;

    for owner in &record.owners {
        tx.execute(
            "INSERT OR IGNORE INTO metadata_owners(target_kind,target_id,connection_id) VALUES(?1,?2,?3)",
            params![kind, id, connection_blob(*owner)],
        )
        .map_err(|e| map_sql_error("writing metadata owner", e))?;
    }
    for owner in old {
        if !record.owners.contains(&owner) {
            tx.execute(
                "DELETE FROM metadata_owners WHERE target_kind=?1 AND target_id=?2 AND connection_id=?3",
                params![kind, id, connection_blob(owner)],
            )
            .map_err(|e| map_sql_error("removing metadata owner", e))?;
        }
    }
    tx.execute(
        "UPDATE metadata_ownership SET revision=?3 WHERE target_kind=?1 AND target_id=?2",
        params![kind, id, record.revision.0],
    )
    .map_err(|e| map_sql_error("setting ownership revision", e))?;
    Ok(())
}
