#![doc = r" Query digests and the SQL clauses of journal page filters."]

use super::*;
use crate::codec::hex_lower;

pub(super) fn query_digest(query: &JournalPageQuery) -> Result<String, StorageError> {
    let mut digest = Sha256::new();
    digest.update(b"clams:journal-page-query:v1\0");
    hash_time(&mut digest, query.time_from);
    hash_time(&mut digest, query.time_to);
    hash_optional_text(&mut digest, query.kind.as_deref())?;
    let account = query.account_id.map(|value| value.to_string());
    let connection = query.connection_id.map(|value| value.to_string());
    hash_optional_text(&mut digest, account.as_deref())?;
    hash_optional_text(&mut digest, connection.as_deref())?;
    hash_length(&mut digest, query.asset_ids.len())?;
    for asset in &query.asset_ids {
        hash_text(&mut digest, &asset.to_string())?;
    }
    hash_length(&mut digest, query.tags.len())?;
    for tag in &query.tags {
        hash_text(&mut digest, tag)?;
    }
    hash_optional_text(&mut digest, query.note_contains.as_deref())?;
    digest.update([match query.order {
        JournalPageOrder::Ascending => 0,
        JournalPageOrder::Descending => 1,
    }]);
    Ok(hex_lower(digest.finalize()))
}

pub(super) fn report_query_digest(query: &JournalReportQuery) -> Result<String, StorageError> {
    let mut digest = Sha256::new();
    digest.update(b"clams:journal-report-query:v1\0");
    hash_time(&mut digest, query.time_from);
    hash_time(&mut digest, query.time_to);
    let account = query.account_id.map(|value| value.to_string());
    let connection = query.connection_id.map(|value| value.to_string());
    hash_optional_text(&mut digest, account.as_deref())?;
    hash_optional_text(&mut digest, connection.as_deref())?;
    hash_length(&mut digest, query.asset_ids.len())?;
    for asset in &query.asset_ids {
        hash_text(&mut digest, &asset.to_string())?;
    }
    Ok(hex_lower(digest.finalize()))
}

pub(super) fn add_asset_membership_clause(
    asset_ids: &[AssetId],
    values: &mut Vec<Value>,
    clauses: &mut Vec<String>,
) {
    if asset_ids.is_empty() {
        return;
    }
    let mut parameters = Vec::with_capacity(asset_ids.len());
    for asset_id in asset_ids {
        values.push(Value::Blob(asset_blob(*asset_id).to_vec()));
        parameters.push(format!("?{}", values.len()));
    }
    clauses.push(format!(
        "EXISTS(SELECT 1 FROM postings s \
         WHERE s.journal_key=j.journal_key AND s.asset_id IN ({}))",
        parameters.join(",")
    ));
}

#[doc = r" Adds the inclusive lower and exclusive upper timestamp bounds on `time_alias`."]
pub(super) fn add_time_window_clauses(
    time_from: Option<clams_ledger::DateTime<clams_ledger::Utc>>,
    time_to: Option<clams_ledger::DateTime<clams_ledger::Utc>>,
    time_alias: &str,
    values: &mut Vec<Value>,
    clauses: &mut Vec<String>,
) {
    if let Some(from) = time_from {
        values.push(Value::Integer(from.timestamp()));
        let seconds = values.len();
        values.push(Value::Integer(i64::from(from.timestamp_subsec_nanos())));
        let nanos = values.len();
        clauses.push(format!(
            "({time_alias}.timestamp_seconds,{time_alias}.timestamp_nanos)>=(?{seconds},?{nanos})"
        ));
    }
    if let Some(to) = time_to {
        values.push(Value::Integer(to.timestamp()));
        let seconds = values.len();
        values.push(Value::Integer(i64::from(to.timestamp_subsec_nanos())));
        let nanos = values.len();
        clauses.push(format!(
            "({time_alias}.timestamp_seconds,{time_alias}.timestamp_nanos)<(?{seconds},?{nanos})"
        ));
    }
}

#[doc = r" Requires an effective posting account; the account is already parameter 1"]
#[doc = r" unless a connection drives the query."]
pub(super) fn add_account_clause(
    account_id: Option<AccountId>,
    connection_driven: bool,
    values: &mut Vec<Value>,
    clauses: &mut Vec<String>,
) {
    let Some(account) = account_id else {
        return;
    };
    let parameter = if connection_driven {
        values.push(Value::Blob(account_blob(account).to_vec()));
        values.len()
    } else {
        1
    };
    clauses.push(format!("EXISTS(SELECT 1 FROM postings p LEFT JOIN effective_adjustments a ON a.journal_id=j.journal_id AND a.event_id=j.canonical_entity_id AND a.line_id=(SELECT l.line_id FROM posting_lines l WHERE l.line_key=p.line_key) WHERE p.journal_key=j.journal_key AND COALESCE(a.account_id,p.account_id)=?{parameter})"));
}

pub(super) fn hash_time(
    digest: &mut Sha256,
    value: Option<clams_ledger::DateTime<clams_ledger::Utc>>,
) {
    match value {
        Some(value) => {
            digest.update([1]);
            digest.update(value.timestamp().to_be_bytes());
            digest.update(value.timestamp_subsec_nanos().to_be_bytes());
        }
        None => digest.update([0]),
    }
}

pub(super) fn hash_optional_text(
    digest: &mut Sha256,
    value: Option<&str>,
) -> Result<(), StorageError> {
    match value {
        Some(value) => {
            digest.update([1]);
            hash_text(digest, value)?;
        }
        None => digest.update([0]),
    }
    Ok(())
}

fn hash_length(digest: &mut Sha256, value: usize) -> Result<(), StorageError> {
    let length = checked_u64_length(value, "encoding journal query identity")?;
    digest.update(length.to_be_bytes());
    Ok(())
}

pub(super) fn hash_text(digest: &mut Sha256, value: &str) -> Result<(), StorageError> {
    hash_length(digest, value.len())?;
    digest.update(value.as_bytes());
    Ok(())
}
