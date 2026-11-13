#![doc = r" Validation of batch key requests."]

use crate::api::{PageLimit, StorageError};
use rusqlite::types::Value;

pub(super) fn validate_batch_keys(
    count: usize,
    limit: PageLimit,
    resource: &'static str,
) -> Result<(), StorageError> {
    let count = u64::try_from(count).map_err(|source| {
        StorageError::InvalidInput(format!("{resource} row count exceeds u64: {source}"))
    })?;
    if count > u64::from(limit.rows()) {
        return Err(StorageError::LimitExceeded {
            resource,
            maximum: u64::from(limit.rows()),
            actual: count,
        });
    }
    Ok(())
}

pub(super) fn requested_text_values(ids: &[String]) -> Result<(String, Vec<Value>), StorageError> {
    let mut sql = String::new();
    let mut values = Vec::with_capacity(ids.len().saturating_mul(2));
    for (ordinal, id) in ids.iter().enumerate() {
        if ordinal != 0 {
            sql.push(',');
        }
        sql.push_str("(?, ?)");
        values.push(Value::Integer(i64::try_from(ordinal).map_err(
            StorageError::invalid_because("batch ordinal exceeds SQLite range"),
        )?));
        values.push(Value::Text(id.clone()));
    }
    Ok((sql, values))
}
