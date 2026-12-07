#![doc = r" Inserts planned journals and unit issues into the journal tables and validates saved overrides against them."]

use crate::api::StorageError;
use clams_journal::JournalEnvelope;
use clams_journal::artifact::{ArtifactError, DirtyUnits, UnitIssue};
use rusqlite::params;

use crate::codec::map_sql_error;
use crate::journal::{
    UNIT_KIND_STATEMENT_EVENT, issue_unit_is_dirty, unit_of_journal, write_postings,
};

pub(super) mod dirty;
pub(crate) mod metadata_reviews;
pub(super) use metadata_reviews::record_metadata_review_issues;

pub(super) fn artifact(error: &ArtifactError) -> StorageError {
    StorageError::InvalidInput(format!("stored journal is unusable: {error}"))
}

pub(super) fn replace_unit_issues(
    transaction: &rusqlite::Connection,
    issues: &[UnitIssue],
    dirty: Option<&DirtyUnits>,
) -> Result<(), StorageError> {
    match dirty {
        None => transaction
            .execute("DELETE FROM issues", [])
            .map(drop)
            .map_err(|error| map_sql_error("clearing unit issues", error))?,
        Some(dirty) => delete_dirty_issues(transaction, dirty)?,
    }
    let mut insert = transaction
        .prepare_cached(
            "INSERT INTO issues(issue_key,code,unit_kind,unit_key,connection_id,detail,event_id) VALUES(?1,?2,?3,?4,?5,?6,?7)",
        )
        .map_err(|error| map_sql_error("preparing unit issue insert", error))?;
    for issue in issues.iter().filter(|issue| {
        dirty.is_none_or(|dirty| issue_unit_is_dirty(dirty, issue.unit_kind, &issue.unit_key))
    }) {
        insert
            .execute(params![
                issue.issue_key,
                issue.code,
                issue.unit_kind,
                issue.unit_key,
                issue
                    .connection_id
                    .map(|id| crate::codec::connection_blob(id).to_vec()),
                issue.detail,
                issue.event_id
            ])
            .map_err(|error| map_sql_error("writing unit issue", error))?;
    }
    Ok(())
}

#[doc = "Deletes the stored issues of the dirty units; the issues of every other unit stay as they are."]
fn delete_dirty_issues(
    transaction: &rusqlite::Connection,
    dirty: &DirtyUnits,
) -> Result<(), StorageError> {
    let has_issues = transaction
        .prepare_cached("SELECT 1 FROM issues LIMIT 1")
        .and_then(|mut stmt| stmt.exists([]))
        .map_err(|error| map_sql_error("checking stored unit issues", error))?;
    if !has_issues {
        return Ok(());
    }
    let mut select = transaction
        .prepare_cached("SELECT issue_key, unit_kind, unit_key FROM issues")
        .map_err(|error| map_sql_error("preparing stored unit issue read", error))?;
    let stored = select
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, Vec<u8>>(2)?,
            ))
        })
        .map_err(|error| map_sql_error("reading stored unit issues", error))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| map_sql_error("reading a stored unit issue", error))?;
    let mut delete = transaction
        .prepare_cached("DELETE FROM issues WHERE issue_key = ?1")
        .map_err(|error| map_sql_error("preparing unit issue delete", error))?;
    for (key, kind, unit) in stored {
        if issue_unit_is_dirty(dirty, kind, &unit) {
            delete
                .execute([key])
                .map_err(|error| map_sql_error("deleting a dirty unit issue", error))?;
        }
    }
    Ok(())
}

pub(super) fn insert_journal(
    transaction: &rusqlite::Connection,
    cache: &mut super::place_journals::JournalWriteCache,
    envelope: &JournalEnvelope,
    encoded_bytes: u64,
    unit: &Unit,
    link_key: Option<&[u8]>,
) -> Result<(), StorageError> {
    let journal = envelope.journal();
    let journal_id = journal.id().as_str();
    let entity = envelope.origin().canonical_entity_id();
    let canonical_kind = envelope.origin().canonical_kind();
    let details = envelope.details();
    transaction
        .prepare_cached(
            "INSERT INTO journals(journal_id,canonical_entity_id,canonical_kind,timestamp_seconds,timestamp_nanos,kind,encoded_bytes,row_count,unit_kind,unit_key,link_key,memo,label,payment_hash,counterparty_address) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15)",
        )
        .and_then(|mut statement| {
            statement.execute(params![
                journal_id,
                entity,
                canonical_kind,
                journal.timestamp().timestamp(),
                i64::from(journal.timestamp().timestamp_subsec_nanos()),
                envelope.kind().as_str(),
                i64::try_from(encoded_bytes).unwrap_or(i64::MAX),
                i64::try_from(journal.postings().len()).unwrap_or(i64::MAX),
                unit.kind,
                unit.key.as_slice(),
                link_key,
                details.memo.as_deref(),
                details.label.as_deref(),
                details.payment_hash.as_deref(),
                details.counterparty_address.as_deref(),
            ])
        })
        .map_err(|error| map_sql_error("writing journal header", error))?;
    let journal_key = transaction.last_insert_rowid();
    write_postings(
        transaction,
        &mut cache.lines,
        &mut cache.instruments,
        cache.daily_rollups.as_mut(),
        envelope,
        journal_key,
    )
    .map_err(|error| artifact(&error))
}

pub(super) struct Unit {
    pub(super) kind: i64,
    pub(super) key: Vec<u8>,
}

pub(super) fn has_statement_heads(
    transaction: &rusqlite::Connection,
) -> Result<bool, StorageError> {
    transaction
        .prepare_cached("SELECT 1 FROM statement_heads LIMIT 1")
        .and_then(|mut statement| statement.exists([]))
        .map_err(|error| map_sql_error("checking stored statement heads", error))
}

pub(super) fn unit_of(
    transaction: &rusqlite::Connection,
    envelope: &JournalEnvelope,
    has_statements: bool,
) -> Result<Unit, StorageError> {
    let event = envelope.origin().canonical_entity_id();
    let planned = has_statements
        && transaction
            .prepare_cached("SELECT 1 FROM statement_heads WHERE id = ?1")
            .and_then(|mut statement| statement.exists([event]))
            .map_err(|error| map_sql_error("looking up the statement event of a journal", error))?;
    Ok(if planned {
        Unit {
            kind: UNIT_KIND_STATEMENT_EVENT,
            key: event.as_bytes().to_vec(),
        }
    } else {
        let (kind, key) = unit_of_journal(
            envelope.origin().canonical_kind(),
            event,
            envelope.id().as_str(),
        );
        Unit { kind, key }
    })
}
