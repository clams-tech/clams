#![doc = "Reads the journals already assigned to a Lightning payment-hash unit."]

use std::collections::HashMap;

use clams_ledger::JournalId;
use rusqlite::{params, params_from_iter, types::Value};

use super::SqliteJournalRead;
use crate::api::{StorageError, journal::JournalEvent};
use crate::codec::{SQLITE_VARIABLE_CHUNK, map_sql_error, placeholders};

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
             AND substr(peer.unit_key,-16)=substr(anchor.unit_key,-16) \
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
        let mut units: HashMap<JournalId, Vec<JournalId>> = HashMap::new();
        let chunk_size = SQLITE_VARIABLE_CHUNK.saturating_sub(1);
        for chunk in ids.chunks(chunk_size) {
            if chunk.is_empty() {
                continue;
            }
            let marks = placeholders(chunk.len());
            let sql = format!(
                "SELECT anchor.journal_id,peer.journal_id FROM journals anchor \
                 CROSS JOIN journals peer \
                 ON peer.unit_kind=anchor.unit_kind \
                 AND substr(peer.unit_key,-16)=substr(anchor.unit_key,-16) \
                 AND peer.unit_key=anchor.unit_key \
                 WHERE anchor.journal_id IN ({marks}) AND anchor.unit_kind=? \
                 ORDER BY anchor.journal_id,peer.timestamp_seconds,peer.timestamp_nanos,peer.journal_id"
            );
            let mut values: Vec<Value> = chunk
                .iter()
                .map(|id| Value::Text(id.as_str().to_owned()))
                .collect();
            values.push(Value::Integer(crate::UNIT_KIND_LIGHTNING_HASH));
            let mut statement = self.view.connection.prepare(&sql).map_err(|error| {
                map_sql_error("preparing batched Lightning unit journals", error)
            })?;
            let rows = statement
                .query_map(params_from_iter(values.iter()), |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })
                .map_err(|error| {
                    map_sql_error("querying batched Lightning unit journals", error)
                })?;
            for row in rows {
                let (anchor, peer) = row.map_err(|error| {
                    map_sql_error("reading batched Lightning unit journal", error)
                })?;
                let anchor = JournalId::new(&anchor).map_err(StorageError::corrupt_because(
                    "invalid Lightning unit anchor identity",
                ))?;
                let peer = JournalId::new(&peer).map_err(StorageError::corrupt_because(
                    "invalid Lightning unit peer identity",
                ))?;
                units.entry(anchor).or_default().push(peer);
            }
        }
        Ok(units)
    }
}
