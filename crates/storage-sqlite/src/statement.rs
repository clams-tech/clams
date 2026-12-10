#![doc = r" Durable statement files, their once-parsed rows and their interpretations."]
use crate::api::StorageError;
use clams_journal::statement::{StatementArchive, StatementArchiveRecord, StatementEventRecord};
use clams_ledger::Revision;
use rusqlite::{Connection, OptionalExtension, params};
mod apply;
mod archives;
mod delete;
mod import;
mod lifecycle;
pub(crate) use lifecycle::delete_wallet_history;
mod reads;
fn sql(error: rusqlite::Error) -> StorageError {
    crate::codec::map_sql_error("accessing statements", error)
}
fn encode(value: &impl serde::Serialize) -> Result<Vec<u8>, StorageError> {
    let json =
        serde_json::to_vec(value).map_err(|e| StorageError::backend("encoding statement", e))?;
    Ok(crate::codec::encode_record_blob(
        clams_source::RecordEncoding::Json,
        &json,
    ))
}
fn decode<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T, StorageError> {
    let (encoding, payload) = crate::codec::decode_record_blob(bytes).ok_or_else(|| {
        StorageError::Corruption("missing or invalid statement encoding tag".into())
    })?;
    if encoding != clams_source::RecordEncoding::Json {
        return Err(StorageError::Corruption(
            "unexpected statement record encoding tag".into(),
        ));
    }
    if payload.len() > clams_journal::statement::MAX_STATEMENT_BYTES {
        return Err(StorageError::Corruption("oversized statement".into()));
    }
    serde_json::from_slice(&payload)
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
    let row = connection
        .query_row(
            "SELECT revision,wallet_id,source,policy_binding,imported_at_ms FROM statement_files WHERE id=?1",
            [id],
            |r| {
                Ok((
                    r.get::<_, u64>(0)?,
                    r.get::<_, Vec<u8>>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, i64>(4)?,
                ))
            },
        )
        .optional()
        .map_err(sql)?;
    row.map(
        |(revision, wallet_bytes, source, policy_binding, imported_at_millis)| {
            let wallet_id = crate::codec::decode_connection(&wallet_bytes)?.to_string();
            Ok(StatementArchiveRecord {
                revision: Revision(revision),
                archive: StatementArchive {
                    id: id.to_owned(),
                    wallet_id,
                    source,
                    policy_binding,
                    imported_at_millis,
                },
            })
        },
    )
    .transpose()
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
