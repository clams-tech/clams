#![doc = "Closes a set of movements over the link keys they expose."]

use std::collections::BTreeSet;

use crate::api::StorageError;
use clams_ledger::ConnectionId;
use rusqlite::OptionalExtension as _;

use super::super::movements::MovementLinkKind;
use crate::SqliteStorage;
use crate::codec::{connection_blob, decode_connection, map_sql_error};

#[doc = "One movement, by connection and movement id."]
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct MovementRef {
    #[doc = "The connection holding the movement."]
    pub connection_id: ConnectionId,
    #[doc = "The movement id within the connection."]
    pub movement_id: Vec<u8>,
}

#[doc = "A movement the closure reached, with the transaction keys it exposes."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChangedMovement {
    #[doc = "The connection holding the movement."]
    pub connection_id: ConnectionId,
    #[doc = "Origin code of the movement."]
    pub origin_kind: u32,
    #[doc = "Origin id of the movement."]
    pub origin_id: Vec<u8>,
    #[doc = "The transaction ids the movement exposes as link keys, in internal byte order."]
    pub transaction_keys: Vec<Vec<u8>>,
    #[doc = "The payment-hash link keys the movement exposes, such as `hash:{payment hash}`."]
    pub payment_hash_keys: Vec<Vec<u8>>,
}

type Key = (u32, Vec<u8>);

impl SqliteStorage {
    #[doc = "The link keys the movements expose."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors."]
    pub fn link_keys_of(
        &self,
        movements: &[MovementRef],
    ) -> Result<Vec<(u32, Vec<u8>)>, StorageError> {
        let mut statement = self
            .connection
            .prepare_cached(
                "SELECT k.key_kind, k.key FROM movements m JOIN movement_link_keys k ON k.movement_key = m.movement_key \
                 WHERE m.connection_id = ?1 AND m.movement_id = ?2",
            )
            .map_err(|error| map_sql_error("reading movement link keys", error))?;
        let mut keys = BTreeSet::new();
        for movement in movements {
            let rows = statement
                .query_map(
                    rusqlite::params![
                        connection_blob(movement.connection_id).to_vec(),
                        movement.movement_id
                    ],
                    |row| Ok((row.get::<_, u32>(0)?, row.get::<_, Vec<u8>>(1)?)),
                )
                .map_err(|error| map_sql_error("reading movement link keys", error))?;
            for row in rows {
                keys.insert(
                    row.map_err(|error| map_sql_error("reading a movement link key", error))?,
                );
            }
        }
        Ok(keys.into_iter().collect())
    }

    #[doc = "The payment-hash link keys the movement of one archive record exposes: the record of `origin` and"]
    #[doc = "`provider_id` in `connection_id`."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors."]
    pub fn payment_hash_keys_of(
        &self,
        connection_id: ConnectionId,
        origin: u32,
        provider_id: &[u8],
    ) -> Result<Vec<Vec<u8>>, StorageError> {
        let mut movement_id = vec![u8::try_from(origin).unwrap_or(u8::MAX)];
        movement_id.extend_from_slice(provider_id);
        Ok(self
            .link_keys_of(&[MovementRef {
                connection_id,
                movement_id,
            }])?
            .into_iter()
            .filter(|(kind, _)| *kind == MovementLinkKind::PaymentHash.code())
            .map(|(_, key)| key)
            .collect())
    }

    #[doc = "Every movement reachable from `seeds` and `keys` by sharing a link key, and every movement spending an"]
    #[doc = "output of a transaction among them, each with its origin. Spenders are not followed further."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors."]
    pub fn close_links(
        &self,
        seeds: &[MovementRef],
        keys: &[(u32, Vec<u8>)],
    ) -> Result<Vec<ChangedMovement>, StorageError> {
        let (mut reached, known) = self.shared_key_closure(seeds, keys)?;
        let mut spenders = Vec::new();
        for (kind, key) in &known {
            if *kind == MovementLinkKind::Txid.code() {
                spenders.extend(
                    self.movements_exposing(&(MovementLinkKind::Spends.code(), key.clone()))?,
                );
            }
        }
        reached.extend(self.shared_key_closure(&spenders, &[])?.0);
        let mut changed = Vec::new();
        for movement in &reached {
            if let Some(found) = self.changed_movement(movement)? {
                changed.push(found);
            }
        }
        Ok(changed)
    }

    fn shared_key_closure(
        &self,
        seeds: &[MovementRef],
        keys: &[(u32, Vec<u8>)],
    ) -> Result<(BTreeSet<MovementRef>, BTreeSet<Key>), StorageError> {
        let mut seen: BTreeSet<MovementRef> = seeds.iter().cloned().collect();
        let mut known: BTreeSet<Key> = BTreeSet::new();
        let mut pending: Vec<Key> = keys.to_vec();
        let mut frontier: Vec<MovementRef> = seeds.to_vec();
        loop {
            pending.extend(self.link_keys_of(&frontier)?);
            frontier.clear();
            for key in std::mem::take(&mut pending) {
                if key.0 != MovementLinkKind::Spends.code() && known.insert(key.clone()) {
                    for movement in self.movements_exposing(&key)? {
                        if seen.insert(movement.clone()) {
                            frontier.push(movement);
                        }
                    }
                }
            }
            if frontier.is_empty() {
                return Ok((seen, known));
            }
        }
    }

    fn movements_exposing(&self, key: &Key) -> Result<Vec<MovementRef>, StorageError> {
        let mut statement = self
            .connection
            .prepare_cached(
                "SELECT m.connection_id, m.movement_id FROM movement_link_keys k JOIN movements m ON m.movement_key = k.movement_key \
                 WHERE k.key_kind = ?1 AND k.key = ?2",
            )
            .map_err(|error| map_sql_error("reading movements by link key", error))?;
        let rows = statement
            .query_map(rusqlite::params![key.0, key.1], |row| {
                Ok((row.get::<_, Vec<u8>>(0)?, row.get::<_, Vec<u8>>(1)?))
            })
            .map_err(|error| map_sql_error("reading movements by link key", error))?;
        let mut movements = Vec::new();
        for row in rows {
            let (connection, movement_id) =
                row.map_err(|error| map_sql_error("reading a movement by link key", error))?;
            movements.push(MovementRef {
                connection_id: decode_connection(&connection)?,
                movement_id,
            });
        }
        Ok(movements)
    }

    fn changed_movement(
        &self,
        movement: &MovementRef,
    ) -> Result<Option<ChangedMovement>, StorageError> {
        let connection = connection_blob(movement.connection_id).to_vec();
        let origin = self
            .connection
            .prepare_cached(
                "SELECT origin_kind, origin_id FROM movements WHERE connection_id = ?1 AND movement_id = ?2",
            )
            .and_then(|mut statement| {
                statement
                    .query_row(rusqlite::params![connection, movement.movement_id], |row| {
                        Ok((row.get::<_, u32>(0)?, row.get::<_, Vec<u8>>(1)?))
                    })
                    .optional()
            })
            .map_err(|error| map_sql_error("reading a movement origin", error))?;
        let Some((origin_kind, origin_id)) = origin else {
            return Ok(None);
        };
        let (mut transaction_keys, mut payment_hash_keys) = (Vec::new(), Vec::new());
        for (kind, key) in self.link_keys_of(std::slice::from_ref(movement))? {
            if kind == MovementLinkKind::Txid.code() {
                transaction_keys.push(key);
            } else if kind == MovementLinkKind::PaymentHash.code() {
                payment_hash_keys.push(key);
            }
        }
        Ok(Some(ChangedMovement {
            connection_id: movement.connection_id,
            origin_kind,
            origin_id,
            transaction_keys,
            payment_hash_keys,
        }))
    }
}
