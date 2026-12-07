#![doc = r" Query digests and the SQL clauses of journal page filters."]

use clams_ledger::Decimal;

use super::*;
use crate::codec::{hex_lower, i128_blob};

pub(super) fn query_digest(query: &JournalPageQuery) -> Result<String, StorageError> {
    let mut digest = Sha256::new();
    digest.update(b"clams:journal-page-query:v1\0");
    hash_time(&mut digest, query.time_from);
    hash_time(&mut digest, query.time_to);
    hash_optional_text(&mut digest, query.kind.as_deref())?;
    if !query.exclude_kinds.is_empty() {
        hash_length(&mut digest, query.exclude_kinds.len())?;
        for excluded in &query.exclude_kinds {
            hash_text(&mut digest, excluded)?;
        }
    }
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
    hash_length(&mut digest, query.tags_any.len())?;
    for tag in &query.tags_any {
        hash_text(&mut digest, tag)?;
    }
    hash_length(&mut digest, query.has_fields.len())?;
    for field in &query.has_fields {
        hash_text(&mut digest, field.as_str())?;
    }
    digest.update([match query.excluded {
        crate::api::journal::JournalExcludedFilter::Include => 0,
        crate::api::journal::JournalExcludedFilter::Exclude => 1,
        crate::api::journal::JournalExcludedFilter::Only => 2,
    }]);
    hash_optional_text(&mut digest, query.event_id.as_deref())?;
    hash_optional_text(&mut digest, query.note_contains.as_deref())?;
    hash_optional_text(&mut digest, query.search.as_deref())?;
    let min_text = query.min_amount.map(|value| value.normalize().to_string());
    let max_text = query.max_amount.map(|value| value.normalize().to_string());
    hash_optional_text(&mut digest, min_text.as_deref())?;
    hash_optional_text(&mut digest, max_text.as_deref())?;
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

pub(crate) fn add_kind_clauses(
    kind: Option<&str>,
    exclude_kinds: &[String],
    values: &mut Vec<Value>,
    clauses: &mut Vec<String>,
) {
    if let Some(kind) = kind {
        values.push(Value::Text(kind.to_owned()));
        clauses.push(format!("j.kind=?{}", values.len()));
    }
    if !exclude_kinds.is_empty() {
        let mut placeholders = Vec::with_capacity(exclude_kinds.len());
        for excluded in exclude_kinds {
            values.push(Value::Text(excluded.clone()));
            placeholders.push(format!("?{}", values.len()));
        }
        clauses.push(format!("j.kind NOT IN ({})", placeholders.join(",")));
    }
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
    time_from: Option<clams_ledger::Timestamp>,
    time_to: Option<clams_ledger::Timestamp>,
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

#[doc = r" Adds an exact SQL posting-amount range predicate across stored posting precisions."]
pub(crate) fn add_amount_clause(
    connection: &rusqlite::Connection,
    min_amount: Option<Decimal>,
    max_amount: Option<Decimal>,
    values: &mut Vec<Value>,
    clauses: &mut Vec<String>,
) -> Result<(), StorageError> {
    if min_amount.is_none() && max_amount.is_none() {
        return Ok(());
    }
    let precisions = stored_posting_precisions(connection)?;
    let mut branches = Vec::with_capacity(precisions.len());
    for precision in precisions {
        if let Some(branch) = precision_amount_branch(precision, min_amount, max_amount, values) {
            branches.push(branch);
        }
    }
    if branches.is_empty() {
        clauses.push("0".to_owned());
    } else {
        clauses.push(format!(
            "EXISTS(SELECT 1 FROM postings amt WHERE amt.journal_key=j.journal_key AND ({}))",
            branches.join(" OR ")
        ));
    }
    Ok(())
}

fn stored_posting_precisions(connection: &rusqlite::Connection) -> Result<Vec<u8>, StorageError> {
    let mut statement = connection
        .prepare("SELECT DISTINCT precision FROM postings ORDER BY precision")
        .map_err(|error| map_sql_error("preparing posting precision lookup", error))?;
    let mut rows = statement
        .query([])
        .map_err(|error| map_sql_error("querying posting precisions", error))?;
    let mut precisions = Vec::new();
    while let Some(row) = rows
        .next()
        .map_err(|error| map_sql_error("reading posting precision", error))?
    {
        let raw: i64 = row
            .get(0)
            .map_err(|error| map_sql_error("decoding posting precision", error))?;
        let precision = u8::try_from(raw)
            .map_err(|error| StorageError::Corruption(format!("invalid precision: {error}")))?;
        precisions.push(precision);
    }
    Ok(precisions)
}

fn precision_amount_branch(
    precision: u8,
    min_amount: Option<Decimal>,
    max_amount: Option<Decimal>,
    values: &mut Vec<Value>,
) -> Option<String> {
    let min_scaled = match min_amount {
        Some(value) => Some(scale_threshold(value, precision, true)?),
        None => None,
    };
    let max_scaled = match max_amount {
        Some(value) => scale_threshold(value, precision, false),
        None => None,
    };
    if let (Some(min_value), Some(max_value)) = (min_scaled, max_scaled)
        && min_value > max_value
    {
        return None;
    }
    values.push(Value::Integer(i64::from(precision)));
    let mut parts = vec![format!("amt.precision=?{}", values.len())];
    if let Some(min_value) = min_scaled {
        values.push(Value::Blob(i128_blob(min_value).to_vec()));
        parts.push(format!("amt.amount_mantissa>=?{}", values.len()));
    }
    if let Some(max_value) = max_scaled {
        values.push(Value::Blob(i128_blob(max_value).to_vec()));
        parts.push(format!("amt.amount_mantissa<=?{}", values.len()));
    }
    Some(format!("({})", parts.join(" AND ")))
}

fn scale_threshold(value: Decimal, target_precision: u8, ceil: bool) -> Option<i128> {
    let mantissa = value.mantissa();
    let scale = value.scale();
    let target = u32::from(target_precision);
    if target >= scale {
        let diff = target.checked_sub(scale)?;
        let factor = 10_i128.checked_pow(diff)?;
        mantissa.checked_mul(factor)
    } else {
        let diff = scale.checked_sub(target)?;
        let factor = 10_i128.checked_pow(diff)?;
        let quotient = mantissa.checked_div(factor)?;
        let remainder = mantissa.checked_rem(factor)?;
        if ceil && remainder > 0 {
            quotient.checked_add(1)
        } else {
            Some(quotient)
        }
    }
}

pub(super) fn hash_time(digest: &mut Sha256, value: Option<clams_ledger::Timestamp>) {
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
