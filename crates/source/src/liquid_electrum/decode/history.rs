#![doc = "Decoding of Liquid Electrum history entries."]
use super::{DecodeError, HistoryEntry};
use crate::Cause;
use elements::Txid;
use serde_json::Value;
use std::collections::BTreeSet;

pub(super) fn decode(value: &Value, max_entries: usize) -> Result<Vec<HistoryEntry>, DecodeError> {
    let rows = value
        .as_array()
        .ok_or(DecodeError::InvalidJson(Cause::Rejected))?;
    if rows.len() > max_entries {
        return Err(DecodeError::HistoryTooLarge);
    }
    let mut entries = Vec::with_capacity(rows.len());
    let mut seen = BTreeSet::new();
    for row in rows {
        let txid = row
            .get("tx_hash")
            .and_then(Value::as_str)
            .ok_or(DecodeError::InvalidField(Cause::Rejected))?
            .parse::<Txid>()
            .map_err(|error| DecodeError::InvalidField(Cause::from(error)))?;
        let height = row
            .get("height")
            .and_then(Value::as_i64)
            .ok_or(DecodeError::InvalidField(Cause::Rejected))?;
        if (height != -1 && (height < 0 || u32::try_from(height).is_err())) || !seen.insert(txid) {
            return Err(DecodeError::InvalidField(Cause::Rejected));
        }
        entries.push(HistoryEntry { txid, height });
    }
    Ok(entries)
}
