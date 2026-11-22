#![doc = r" Durable statement files, their once-parsed rows and their interpretations."]
use crate::api::StorageError;
use clams_journal::statement::{StatementArchive, StatementArchiveRecord, StatementEventRecord};
use clams_ledger::Revision;
use rusqlite::{Connection, OptionalExtension, params};
mod apply;
mod import;
mod lifecycle;
pub(crate) use lifecycle::guard_deletion;
mod reads;
fn sql(error: rusqlite::Error) -> StorageError {
    crate::codec::map_sql_error("accessing statements", error)
}
fn encode(value: &impl serde::Serialize) -> Result<Vec<u8>, StorageError> {
    serde_json::to_vec(value).map_err(|e| StorageError::backend("encoding statement", e))
}
fn decode<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T, StorageError> {
    if bytes.len() > clams_journal::statement::MAX_STATEMENT_BYTES {
        return Err(StorageError::Corruption("oversized statement".into()));
    }
    serde_json::from_slice(bytes)
        .map_err(|e| StorageError::Corruption(format!("invalid statement: {e}")))
}
fn valid_archive_key(id: &str) -> Result<(), StorageError> {
    if id.is_empty() || id.len() > clams_journal::statement::MAX_STATEMENT_ARCHIVE_ID_BYTES {
        return Err(StorageError::InvalidInput("invalid statement key".into()));
    }
    Ok(())
}
fn valid_event_key(id: &str) -> Result<(), StorageError> {
    if id.is_empty() || id.len() > clams_journal::statement::MAX_STATEMENT_EVENT_ID_BYTES {
        return Err(StorageError::InvalidInput(
            "invalid statement event key".into(),
        ));
    }
    Ok(())
}
fn archive_at(
    connection: &Connection,
    id: &str,
) -> Result<Option<StatementArchiveRecord>, StorageError> {
    valid_archive_key(id)?;
    connection
        .query_row(
            "SELECT revision,wallet_id,source,policy_binding,imported_at FROM statement_files WHERE id=?1",
            [id],
            |r| {
                Ok(StatementArchiveRecord {
                    revision: Revision(r.get(0)?),
                    archive: StatementArchive {
                        id: id.to_owned(),
                        wallet_id: r.get(1)?,
                        source: r.get(2)?,
                        policy_binding: r.get(3)?,
                        imported_at_millis: r.get(4)?,
                    },
                })
            },
        )
        .optional()
        .map_err(sql)
}
fn event_at(
    connection: &Connection,
    id: &str,
) -> Result<Option<StatementEventRecord>, StorageError> {
    valid_event_key(id)?;
    let row: Option<(u64, String, Vec<u8>)> = connection
        .query_row(
            "SELECT revision,archive_id,record FROM statement_events WHERE id=?1 ORDER BY revision DESC LIMIT 1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .map_err(sql)?;
    row.map(|(revision, archive, bytes)| {
        let record: StatementEventRecord = decode(&bytes)?;
        validate_event(&record, id, revision, &archive)?;
        Ok(record)
    })
    .transpose()
}
fn event_at_revision(
    connection: &Connection,
    id: &str,
    revision: Revision,
) -> Result<Option<StatementEventRecord>, StorageError> {
    valid_event_key(id)?;
    let encoded_revision = i64::try_from(revision.0)
        .map_err(StorageError::invalid_because("invalid statement revision"))?;
    if encoded_revision == 0 {
        return Err(StorageError::InvalidInput(
            "invalid statement revision".into(),
        ));
    }
    let row: Option<(String, Vec<u8>)> = connection
        .query_row(
            "SELECT archive_id,record FROM statement_events WHERE id=?1 AND revision=?2",
            params![id, encoded_revision],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(sql)?;
    row.map(|(archive, bytes)| {
        let record: StatementEventRecord = decode(&bytes)?;
        validate_event(&record, id, revision.0, &archive)?;
        Ok(record)
    })
    .transpose()
}
fn validate_event(
    record: &StatementEventRecord,
    id: &str,
    revision: u64,
    archive: &str,
) -> Result<(), StorageError> {
    crate::api::statement::validate_event_record(record)?;
    if record.event.id != id || record.revision.0 != revision || record.event.archive_id != archive
    {
        return Err(StorageError::Corruption(
            "statement event columns disagree".into(),
        ));
    }
    Ok(())
}
pub(crate) fn store_event(
    connection: &Connection,
    record: &StatementEventRecord,
) -> Result<(), StorageError> {
    crate::api::statement::validate_event_record(record)?;
    let encoded = encode(record)?;
    if encoded.len() > clams_journal::statement::MAX_STATEMENT_BYTES {
        return Err(StorageError::InvalidInput(
            "statement event exceeds its archive byte bound".into(),
        ));
    }
    connection
        .execute(
            "INSERT INTO statement_events VALUES(?1,?2,?3,?4)",
            params![
                record.event.id,
                record.revision.0,
                record.event.archive_id,
                encoded
            ],
        )
        .map_err(sql)?;
    connection
        .execute(
            "INSERT INTO statement_heads VALUES(?1,?2) ON CONFLICT(id) DO UPDATE SET revision=excluded.revision WHERE excluded.revision>statement_heads.revision",
            params![record.event.id, record.revision.0],
        )
        .map_err(sql)?;
    Ok(())
}
