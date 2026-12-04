#![doc = "Brings a connection's stored movements in line with prepared ones, rewriting only those that differ."]

use std::collections::BTreeSet;

use crate::SqliteStorage;
use crate::api::StorageError;
use crate::codec::{connection_blob, map_sql_error};
use crate::write::{begin_scoped, commit_traced};
use clams_ledger::ConnectionId;
use rusqlite::{Connection, OptionalExtension, params};

use super::movements::{PreparedMovement, insert_movement};

impl SqliteStorage {
    #[doc = "How many movements the connection holds."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors."]
    pub fn count_movements(&self, connection_id: ConnectionId) -> Result<u64, StorageError> {
        self.connection
            .query_row(
                "SELECT COUNT(*) FROM movements WHERE connection_id = ?1",
                params![connection_blob(connection_id)],
                |row| row.get(0),
            )
            .map_err(|error| map_sql_error("counting movements", error))
    }

    #[doc = "Stores `movements` for the connection, replacing a stored movement of the same id only when its"]
    #[doc = "origin, time or link keys differ and leaving identical ones untouched. Movements the connection holds"]
    #[doc = "that `movements` does not name stay."]
    #[doc = ""]
    #[doc = "Derived data: the root revision does not move."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors."]
    pub fn sync_movements(
        &mut self,
        connection_id: ConnectionId,
        movements: &[PreparedMovement],
    ) -> Result<(), StorageError> {
        let transaction = begin_scoped(&mut self.connection, "syncing movements")?;
        let connection = connection_blob(connection_id);
        for movement in movements {
            if let Some(stored) = stored(&transaction, &connection, movement)? {
                if stored.origin_kind == movement.origin_kind
                    && stored.origin_id == movement.origin_id
                    && stored.occurred_at == movement.occurred_at
                    && same_link_keys(&transaction, stored.key, movement)?
                {
                    continue;
                }
                transaction
                    .execute(
                        "DELETE FROM movement_link_keys WHERE movement_key = ?1",
                        params![stored.key],
                    )
                    .map_err(|error| map_sql_error("replacing movement link keys", error))?;
                transaction
                    .execute(
                        "DELETE FROM movements WHERE movement_key = ?1",
                        params![stored.key],
                    )
                    .map_err(|error| map_sql_error("replacing a movement", error))?;
            }
            insert_movement(&transaction, &connection, movement)?;
        }
        commit_traced(transaction, movements.len())
            .map_err(|error| map_sql_error("committing synced movements", error))
    }
}

struct StoredMovement {
    key: i64,
    origin_kind: u32,
    origin_id: Vec<u8>,
    occurred_at: u64,
}

fn stored(
    connection: &Connection,
    connection_id: &[u8],
    movement: &PreparedMovement,
) -> Result<Option<StoredMovement>, StorageError> {
    connection
        .prepare_cached(
            "SELECT movement_key, origin_kind, origin_id, occurred_at FROM movements \
             WHERE connection_id = ?1 AND movement_id = ?2",
        )
        .and_then(|mut statement| {
            statement
                .query_row(params![connection_id, movement.movement_id], |row| {
                    Ok(StoredMovement {
                        key: row.get(0)?,
                        origin_kind: row.get(1)?,
                        origin_id: row.get(2)?,
                        occurred_at: row.get(3)?,
                    })
                })
                .optional()
        })
        .map_err(|error| map_sql_error("looking up a movement", error))
}

fn same_link_keys(
    connection: &Connection,
    movement_key: i64,
    movement: &PreparedMovement,
) -> Result<bool, StorageError> {
    let mut statement = connection
        .prepare_cached("SELECT key_kind, key FROM movement_link_keys WHERE movement_key = ?1")
        .map_err(|error| map_sql_error("reading movement link keys", error))?;
    let stored = statement
        .query_map(params![movement_key], |row| {
            Ok((row.get::<_, u32>(0)?, row.get::<_, Vec<u8>>(1)?))
        })
        .and_then(Iterator::collect::<Result<BTreeSet<_>, _>>)
        .map_err(|error| map_sql_error("reading movement link keys", error))?;
    let prepared = movement
        .link_keys
        .iter()
        .map(|(kind, key)| (kind.code(), key.clone()))
        .collect::<BTreeSet<_>>();
    Ok(stored == prepared)
}
