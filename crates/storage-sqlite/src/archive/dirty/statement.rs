#![doc = "Dirty statement-unit detection across new imports, removals and archive rollbacks."]

use rusqlite::{Connection, params};

use crate::api::StorageError;
use crate::codec::map_sql_error;
use crate::journal::UNIT_KIND_STATEMENT_EVENT;
use crate::{SqliteReadView, SqliteStorage};

impl SqliteStorage {
    #[doc = "The statement events whose current record was written after `revision`, the statement units"]
    #[doc = "of stored journals and issues whose event is no longer current, and active events on"]
    #[doc = "connections whose archive removed rows after `revision`."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors."]
    pub fn dirty_statement_units(
        &self,
        revision: u64,
    ) -> Result<Vec<(i64, Vec<u8>)>, StorageError> {
        read_dirty_statement_units(&self.connection, revision)
    }
}

impl SqliteReadView {
    #[doc = "The statement events of this snapshot stored after `revision`, the units of statements that"]
    #[doc = "no longer exist, and active events on connections whose archive removed rows after `revision`."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors."]
    pub fn dirty_statement_units(
        &self,
        revision: u64,
    ) -> Result<Vec<(i64, Vec<u8>)>, StorageError> {
        read_dirty_statement_units(&self.connection, revision)
    }
}

fn read_dirty_statement_units(
    connection: &Connection,
    revision: u64,
) -> Result<Vec<(i64, Vec<u8>)>, StorageError> {
    let mut statement = connection
        .prepare_cached(
            "SELECT CAST(e.id AS BLOB) FROM statement_events e JOIN statement_heads h ON h.id = e.id AND h.revision = e.revision WHERE e.revision > ?1 \
             UNION SELECT unit_key FROM journals j WHERE j.unit_kind = ?2 AND NOT EXISTS (SELECT 1 FROM statement_heads h WHERE h.id = CAST(j.unit_key AS TEXT)) \
             UNION SELECT unit_key FROM issues i WHERE i.unit_kind = ?2 AND NOT EXISTS (SELECT 1 FROM statement_heads h WHERE h.id = CAST(i.unit_key AS TEXT)) \
             UNION SELECT CAST(h.id AS BLOB) FROM statement_heads h JOIN statement_events e ON e.id = h.id AND e.revision = h.revision JOIN statement_files f ON f.id = e.archive_id JOIN connections c ON c.id = f.wallet_id WHERE c.removal_revision > ?1",
        )
        .map_err(|error| map_sql_error("reading dirty statement events", error))?;
    let rows = statement
        .query_map(params![revision, UNIT_KIND_STATEMENT_EVENT], |row| {
            Ok((UNIT_KIND_STATEMENT_EVENT, row.get::<_, Vec<u8>>(0)?))
        })
        .map_err(|error| map_sql_error("reading dirty statement events", error))?;
    rows.map(|row| row.map_err(|error| map_sql_error("reading a dirty statement event", error)))
        .collect()
}
