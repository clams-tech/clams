#![doc = "Stored movements linking archived source records to journals: origin codes, link kinds, paged reads, and clearing, removing and appending a connection's movements."]

use crate::api::StorageError;
use clams_ledger::ConnectionId;
use rusqlite::params;

use crate::SqliteStorage;
use crate::codec::{connection_blob, map_sql_error};
use crate::write::{begin_scoped, commit_traced};

#[doc = "Origin code of a movement that is one on-chain transaction; its origin id is the txid bytes."]
pub const ONCHAIN_TRANSACTION_ORIGIN: u32 = 1;

#[doc = "What a movement link key names. Movements of different connections that share a key are candidates to link."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MovementLinkKind {
    #[doc = "A transaction id, 32 bytes."]
    Txid,
    #[doc = "The settlement correlation text of a Lightning record, up to 128 bytes; the engine owns its format."]
    PaymentHash,
    #[doc = "A transfer id a statement provider assigns to both sides of a transfer. Reserved: no rule populates it yet."]
    ProviderTransfer,
    #[doc = "A key the user supplies to link two movements. Reserved: no command populates it yet."]
    UserLink,
    #[doc = "The id of a transaction a transaction spends an output of, 32 bytes. Directional: a change to the spent transaction changes the spender, not the other way round."]
    Spends,
}

impl MovementLinkKind {
    #[doc = "The stored code for this link kind."]
    #[must_use]
    pub const fn code(self) -> u32 {
        match self {
            Self::Txid => 1,
            Self::PaymentHash => 2,
            Self::ProviderTransfer => 3,
            Self::UserLink => 4,
            Self::Spends => 5,
        }
    }
}

#[doc = "One movement: its origin and the link keys it exposes."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PreparedMovement {
    #[doc = "Identifier unique within the connection."]
    pub movement_id: Vec<u8>,
    #[doc = "Origin code, such as [`ONCHAIN_TRANSACTION_ORIGIN`]."]
    pub origin_kind: u32,
    #[doc = "Origin identifier within its kind."]
    pub origin_id: Vec<u8>,
    #[doc = "Unix seconds the movement happened."]
    pub occurred_at: u64,
    #[doc = "Keys other movements can share with this one."]
    pub link_keys: Vec<(MovementLinkKind, Vec<u8>)>,
}

#[doc = "One movement that exposes a link key, with the archive record it came from."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LinkedMovement {
    #[doc = "The link key."]
    pub key: Vec<u8>,
    #[doc = "Connection holding the movement."]
    pub connection_id: ConnectionId,
    #[doc = "Movement id within the connection."]
    pub movement_id: Vec<u8>,
    #[doc = "Origin code of the movement."]
    pub origin_kind: u32,
    #[doc = "Origin id of the movement; the provider id of a record."]
    pub origin_id: Vec<u8>,
}

#[doc = "Position after which a [`SqliteStorage::linked_movements_page`] read resumes."]
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct LinkedMovementCursor {
    #[doc = "Key of the last movement read."]
    pub key: Vec<u8>,
    #[doc = "Connection of the last movement read."]
    pub connection_id: Vec<u8>,
    #[doc = "Movement id of the last movement read."]
    pub movement_id: Vec<u8>,
}

pub(super) fn insert_movement(
    connection: &rusqlite::Connection,
    connection_id: &[u8],
    movement: &PreparedMovement,
) -> Result<(), StorageError> {
    connection
        .prepare_cached(
            "INSERT INTO movements(connection_id, movement_id, origin_kind, origin_override, \
             occurred_at) VALUES(?1, ?2, ?3, NULLIF(?4, ?2), ?5)",
        )
        .and_then(|mut statement| {
            statement.execute(params![
                connection_id,
                movement.movement_id,
                movement.origin_kind,
                movement.origin_id,
                movement.occurred_at
            ])
        })
        .map_err(|error| map_sql_error("storing a movement", error))?;
    let movement_key = connection.last_insert_rowid();
    for (kind, key) in &movement.link_keys {
        connection
            .prepare_cached(
                "INSERT OR IGNORE INTO movement_link_keys(movement_key, key_kind, key) \
                 VALUES(?1, ?2, ?3)",
            )
            .and_then(|mut statement| statement.execute(params![movement_key, kind.code(), key]))
            .map_err(|error| map_sql_error("storing a movement link key", error))?;
    }
    Ok(())
}

impl SqliteStorage {
    #[doc = "Reads up to `limit` movements exposing a key of `kind`, ordered by key, connection and movement id, after `cursor` when given."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors."]
    pub fn linked_movements_page(
        &self,
        kind: MovementLinkKind,
        cursor: Option<&LinkedMovementCursor>,
        limit: usize,
    ) -> Result<(Vec<LinkedMovement>, Option<LinkedMovementCursor>), StorageError> {
        let start = cursor.cloned().unwrap_or_default();
        let limit = i64::try_from(limit).map_err(StorageError::invalid_because(
            "movement page limit is out of range",
        ))?;
        let mut statement = self
            .connection
            .prepare_cached(
                "SELECT k.key, m.connection_id, m.movement_id, m.origin_kind, m.origin_id \
                 FROM movement_link_keys k JOIN movements m ON m.movement_key = k.movement_key \
                 WHERE k.key_kind = ?1 AND k.key >= ?2 \
                 AND (k.key, m.connection_id, m.movement_id) > (?2, ?3, ?4) \
                 ORDER BY k.key, m.connection_id, m.movement_id LIMIT ?5",
            )
            .map_err(|error| map_sql_error("reading linked movements", error))?;
        let rows = statement
            .query_map(
                params![
                    kind.code(),
                    start.key,
                    start.connection_id,
                    start.movement_id,
                    limit
                ],
                |row| {
                    Ok((
                        row.get::<_, Vec<u8>>(0)?,
                        row.get::<_, Vec<u8>>(1)?,
                        row.get::<_, Vec<u8>>(2)?,
                        row.get::<_, u32>(3)?,
                        row.get::<_, Vec<u8>>(4)?,
                    ))
                },
            )
            .map_err(|error| map_sql_error("reading linked movements", error))?;
        let mut page = Vec::new();
        let mut next = None;
        for row in rows {
            let (key, connection, movement_id, origin_kind, origin_id) =
                row.map_err(|error| map_sql_error("reading a linked movement", error))?;
            next = Some(LinkedMovementCursor {
                key: key.clone(),
                connection_id: connection.clone(),
                movement_id: movement_id.clone(),
            });
            page.push(LinkedMovement {
                key,
                connection_id: crate::codec::decode_connection(&connection)?,
                movement_id,
                origin_kind,
                origin_id,
            });
        }
        Ok((page, next))
    }

    #[doc = "Every movement exposing exactly `key` as a link key of `kind`, with the archive record it came from."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors."]
    pub fn linked_movements_of(
        &self,
        kind: MovementLinkKind,
        key: &[u8],
    ) -> Result<Vec<LinkedMovement>, StorageError> {
        let mut statement = self
            .connection
            .prepare_cached(
                "SELECT m.connection_id, m.movement_id, m.origin_kind, m.origin_id \
                 FROM movement_link_keys k JOIN movements m ON m.movement_key = k.movement_key \
                 WHERE k.key_kind = ?1 AND k.key = ?2 ORDER BY m.connection_id, m.movement_id",
            )
            .map_err(|error| map_sql_error("reading linked movements", error))?;
        let rows = statement
            .query_map(params![kind.code(), key], |row| {
                Ok((
                    row.get::<_, Vec<u8>>(0)?,
                    row.get::<_, Vec<u8>>(1)?,
                    row.get::<_, u32>(2)?,
                    row.get::<_, Vec<u8>>(3)?,
                ))
            })
            .map_err(|error| map_sql_error("reading linked movements", error))?;
        rows.map(|row| {
            let (connection, movement_id, origin_kind, origin_id) =
                row.map_err(|error| map_sql_error("reading a linked movement", error))?;
            Ok(LinkedMovement {
                key: key.to_vec(),
                connection_id: crate::codec::decode_connection(&connection)?,
                movement_id,
                origin_kind,
                origin_id,
            })
        })
        .collect()
    }

    #[doc = "Deletes every movement and link key of the connection."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors."]
    pub fn clear_movements(&mut self, connection_id: ConnectionId) -> Result<(), StorageError> {
        let transaction = begin_scoped(&mut self.connection, "clearing movements")?;
        let connection = connection_blob(connection_id);
        let any = transaction
            .prepare_cached("SELECT 1 FROM movements WHERE connection_id = ?1 LIMIT 1")
            .and_then(|mut statement| statement.exists(params![connection]))
            .map_err(|error| map_sql_error("checking stored movements", error))?;
        if any {
            transaction
                .execute(
                    "DELETE FROM movement_link_keys WHERE movement_key IN \
                     (SELECT movement_key FROM movements WHERE connection_id = ?1)",
                    params![connection],
                )
                .map_err(|error| map_sql_error("clearing movement link keys", error))?;
            transaction
                .execute(
                    "DELETE FROM movements WHERE connection_id = ?1",
                    params![connection],
                )
                .map_err(|error| map_sql_error("clearing movements", error))?;
        }
        commit_traced(transaction, 1)
            .map_err(|error| map_sql_error("committing cleared movements", error))
    }

    #[doc = "Deletes the named movements of the connection with their link keys; absent ids are ignored."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors."]
    pub fn remove_movements(
        &mut self,
        connection_id: ConnectionId,
        movement_ids: &[Vec<u8>],
    ) -> Result<(), StorageError> {
        let transaction = begin_scoped(&mut self.connection, "removing movements")?;
        for id in movement_ids {
            transaction
                .prepare_cached(
                    "DELETE FROM movement_link_keys WHERE movement_key IN \
                     (SELECT movement_key FROM movements WHERE connection_id = ?1 AND movement_id = ?2)",
                )
                .and_then(|mut statement| {
                    statement.execute(params![connection_blob(connection_id), id])
                })
                .map_err(|error| map_sql_error("removing movement link keys", error))?;
            transaction
                .prepare_cached(
                    "DELETE FROM movements WHERE connection_id = ?1 AND movement_id = ?2",
                )
                .and_then(|mut statement| {
                    statement.execute(params![connection_blob(connection_id), id])
                })
                .map_err(|error| map_sql_error("removing a movement", error))?;
        }
        commit_traced(transaction, movement_ids.len())
            .map_err(|error| map_sql_error("committing removed movements", error))
    }

    #[doc = "Adds prepared movements and their link keys in one transaction."]
    #[doc = ""]
    #[doc = "Derived data: the root revision does not move."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors, including a movement the connection already holds."]
    pub fn append_movements(
        &mut self,
        connection_id: ConnectionId,
        movements: &[PreparedMovement],
    ) -> Result<(), StorageError> {
        let transaction = begin_scoped(&mut self.connection, "storing movements")?;
        let connection = connection_blob(connection_id);
        for movement in movements {
            insert_movement(&transaction, &connection, movement)?;
        }
        commit_traced(transaction, movements.len())
            .map_err(|error| map_sql_error("committing movements", error))
    }

    #[doc = "The movements of every connection that expose `key`, as `(connection, movement id)` pairs."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors."]
    pub fn movements_with_link_key(
        &self,
        kind: MovementLinkKind,
        key: &[u8],
    ) -> Result<Vec<(ConnectionId, Vec<u8>)>, StorageError> {
        let mut statement = self
            .connection
            .prepare_cached(
                "SELECT m.connection_id, m.movement_id FROM movement_link_keys k \
                 JOIN movements m ON m.movement_key = k.movement_key \
                 WHERE k.key_kind = ?1 AND k.key = ?2 ORDER BY m.connection_id, m.movement_id",
            )
            .map_err(|error| map_sql_error("reading movement link keys", error))?;
        let rows = statement
            .query_map(params![kind.code(), key], |row| {
                Ok((row.get::<_, Vec<u8>>(0)?, row.get::<_, Vec<u8>>(1)?))
            })
            .map_err(|error| map_sql_error("reading movement link keys", error))?;
        rows.map(|row| {
            let (connection, movement) =
                row.map_err(|error| map_sql_error("reading a movement link key", error))?;
            Ok((crate::codec::decode_connection(&connection)?, movement))
        })
        .collect()
    }
}
