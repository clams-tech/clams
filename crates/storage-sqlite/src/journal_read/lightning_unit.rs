#![doc = "Reads the journals already assigned to a Lightning payment-hash unit."]

use clams_ledger::JournalId;
use rusqlite::params;

use super::SqliteJournalRead;
use crate::api::{StorageError, journal::JournalEvent};
use crate::codec::map_sql_error;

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
        let ids = statement
            .query_map(
                params![id.as_str(), crate::UNIT_KIND_LIGHTNING_HASH],
                |row| row.get::<_, String>(0),
            )
            .map_err(|error| map_sql_error("querying Lightning unit journals", error))?;
        let mut events = Vec::new();
        for id in ids {
            let id = id.map_err(|error| map_sql_error("reading Lightning unit journal", error))?;
            let id = JournalId::new(&id).map_err(StorageError::corrupt_because(
                "invalid Lightning unit journal identity",
            ))?;
            if let Some(event) = self.get(&id)? {
                events.push(event);
            }
        }
        Ok(events)
    }
}
