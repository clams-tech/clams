#![doc = "Reads the journals already assigned to a Lightning payment-hash unit."]

use std::collections::HashMap;

use clams_ledger::JournalId;
use rusqlite::{params, params_from_iter, types::Value};

use super::SqliteJournalRead;
use crate::api::{StorageError, journal::JournalEvent};
use crate::codec::{
    SQLITE_VARIABLE_CHUNK, in_list_bucket, map_sql_error, pad_in_list, placeholders,
};

impl SqliteJournalRead<'_> {
    #[doc = "Reads a journal's payment-hash unit in timestamp and journal-identity order."]
    #[doc = "Returns an empty set when the journal does not belong to such a unit."]
    #[doc = "# Errors"]
    #[doc = "Returns journal decoding or SQLite failures."]
    pub fn lightning_unit(&self, id: &JournalId) -> Result<Vec<JournalEvent>, StorageError> {
        let mut statement = self
            .view
            .connection
            .prepare_cached(
                "SELECT peer.journal_id FROM journals anchor JOIN journals peer \
             ON peer.unit_kind=anchor.unit_kind \
             AND peer.unit_key=anchor.unit_key \
             WHERE anchor.journal_id=?1 AND anchor.unit_kind=?2 \
             ORDER BY peer.timestamp_seconds,peer.timestamp_nanos,peer.journal_id",
            )
            .map_err(|error| map_sql_error("preparing Lightning unit journals", error))?;
        let rows = statement
            .query_map(
                params![id.as_str(), crate::UNIT_KIND_LIGHTNING_HASH],
                |row| row.get::<_, String>(0),
            )
            .map_err(|error| map_sql_error("querying Lightning unit journals", error))?;
        let mut ids = Vec::new();
        for row in rows {
            let text =
                row.map_err(|error| map_sql_error("reading Lightning unit journal", error))?;
            ids.push(JournalId::new(&text).map_err(StorageError::corrupt_because(
                "invalid Lightning unit journal identity",
            ))?);
        }
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        Ok(self
            .get_many(&ids)?
            .into_iter()
            .filter_map(|item| item.event)
            .collect())
    }

    #[doc = "Reads the ordered peer journal identities of each requested journal's payment-hash unit in batches."]
    #[doc = "# Errors"]
    #[doc = "Returns journal identity decoding or SQLite failures."]
    pub fn lightning_unit_ids_many(
        &self,
        ids: &[JournalId],
    ) -> Result<HashMap<JournalId, Vec<JournalId>>, StorageError> {
        let mut raw: HashMap<JournalId, Vec<(i64, i64, JournalId)>> =
            HashMap::with_capacity(ids.len());
        let known: HashMap<&str, &JournalId> = ids.iter().map(|id| (id.as_str(), id)).collect();
        let chunk_size = SQLITE_VARIABLE_CHUNK.saturating_sub(1);
        for chunk in ids.chunks(chunk_size) {
            if chunk.is_empty() {
                continue;
            }
            let bucket = in_list_bucket(chunk.len(), chunk_size);
            let marks = placeholders(bucket);
            let sql = format!(
                "SELECT anchor.journal_id,peer.journal_id,peer.timestamp_seconds,peer.timestamp_nanos \
                 FROM journals anchor INDEXED BY journals_id \
                 CROSS JOIN journals peer \
                 ON peer.unit_kind=anchor.unit_kind \
                 AND peer.unit_key=anchor.unit_key \
                 WHERE anchor.journal_id IN ({marks}) AND anchor.unit_kind=?"
            );
            let mut values: Vec<Value> = pad_in_list(chunk, bucket)
                .map(|id| Value::Text(id.as_str().to_owned()))
                .collect();
            values.push(Value::Integer(crate::UNIT_KIND_LIGHTNING_HASH));
            let mut statement = self.view.connection.prepare_cached(&sql).map_err(|error| {
                map_sql_error("preparing batched Lightning unit journals", error)
            })?;
            let mut rows = statement
                .query(params_from_iter(values.iter()))
                .map_err(|error| {
                    map_sql_error("querying batched Lightning unit journals", error)
                })?;
            while let Some(row) = rows
                .next()
                .map_err(|error| map_sql_error("reading batched Lightning unit journal", error))?
            {
                let anchor_text = row
                    .get_ref(0)
                    .and_then(|value| value.as_str().map_err(Into::into))
                    .map_err(|error| {
                        map_sql_error("reading batched Lightning unit journal", error)
                    })?;
                let peer_text = row
                    .get_ref(1)
                    .and_then(|value| value.as_str().map_err(Into::into))
                    .map_err(|error| {
                        map_sql_error("reading batched Lightning unit journal", error)
                    })?;
                let seconds: i64 = row.get(2).map_err(|error| {
                    map_sql_error("reading batched Lightning unit journal", error)
                })?;
                let nanos: i64 = row.get(3).map_err(|error| {
                    map_sql_error("reading batched Lightning unit journal", error)
                })?;
                let anchor = resolve_unit_id(
                    anchor_text,
                    &known,
                    "invalid Lightning unit anchor identity",
                )?;
                let peer =
                    resolve_unit_id(peer_text, &known, "invalid Lightning unit peer identity")?;
                raw.entry(anchor)
                    .or_insert_with(|| Vec::with_capacity(2))
                    .push((seconds, nanos, peer));
            }
        }
        Ok(raw
            .into_iter()
            .map(|(anchor, mut peers)| {
                if peers.len() > 1 {
                    peers.sort_by(|left, right| {
                        (left.0, left.1, &left.2).cmp(&(right.0, right.1, &right.2))
                    });
                }
                (anchor, peers.into_iter().map(|(_, _, peer)| peer).collect())
            })
            .collect())
    }
}

fn resolve_unit_id(
    text: &str,
    known: &HashMap<&str, &JournalId>,
    error_context: &'static str,
) -> Result<JournalId, StorageError> {
    if let Some(&existing) = known.get(text) {
        return Ok(existing.clone());
    }
    JournalId::new(text).map_err(StorageError::corrupt_because(error_context))
}
