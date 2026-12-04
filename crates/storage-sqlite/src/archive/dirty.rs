#![doc = "Reads that find the sources, movements and statement events a journal build must redo since the last generation."]

use crate::api::StorageError;
use clams_ledger::{ConnectionId, Instrument};
use rusqlite::{Connection, params};

use super::movements::ONCHAIN_TRANSACTION_ORIGIN;
use crate::codec::{connection_blob, decode_connection, map_sql_error};
use crate::journal::{UNIT_KIND_MANAGED_BALANCE, UNIT_KIND_STATEMENT_EVENT};
use crate::{SqliteReadView, SqliteStorage};

mod closure;
pub use closure::{ChangedMovement, MovementRef};

#[doc = "What the last generation recorded about one connection."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StoredSource {
    #[doc = "The connection's `data_revision` when the generation was built."]
    pub data_revision: u64,
    #[doc = "The connection's policy revision when the generation was built."]
    pub policy_revision: u64,
    #[doc = "The connection's configuration revision when the generation was built."]
    pub configuration_revision: u64,
    #[doc = "Whether the connection was active."]
    pub active: bool,
    #[doc = "The network of an eligible owned Bitcoin wallet or node, when it was one."]
    pub network: Option<String>,
    #[doc = "Whether the connection's archive scan took part in the on-chain build."]
    pub included: bool,
}

#[doc = "One connection as it stands now, with what the last generation recorded about it."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConnectionSource {
    #[doc = "The connection."]
    pub connection_id: ConnectionId,
    #[doc = "Whether the connection is active."]
    pub active: bool,
    #[doc = "Whether the connection is a Lightning node, whose channel facts can change any on-chain journal of its network."]
    pub node: bool,
    #[doc = "Whether the connection is a plugin connection, whose managed-balance activities journal under their transfer's or their own unit."]
    pub plugin: bool,
    #[doc = "The connection's `data_revision`."]
    pub data_revision: u64,
    #[doc = "The root revision of the last checkpoint that deleted an archive row of the connection."]
    pub removal_revision: u64,
    #[doc = "The connection's policy revision, zero without a policy."]
    pub policy_revision: u64,
    #[doc = "The connection's configuration revision, zero without a configuration."]
    pub configuration_revision: u64,
    #[doc = "The last generation's record of the connection; `None` for a connection it did not know."]
    pub previous: Option<StoredSource>,
}

#[doc = "Each archive table with its origin code and whether its rows can also name a movement by their bare key: only a"]
#[doc = "wallet's transaction movement is its txid alone; every other movement is its origin code followed by its key."]
const MOVEMENT_TABLES: [(u32, &str, bool); 9] = [
    (ONCHAIN_TRANSACTION_ORIGIN, "connection_transactions", true),
    (super::LN_INVOICE_ORIGIN, "ln_invoices", false),
    (super::LN_PAYMENT_ORIGIN, "ln_payments", false),
    (super::LN_FORWARD_ORIGIN, "ln_forwards", false),
    (super::LN_CHANNEL_MOVE_ORIGIN, "ln_channel_moves", false),
    (super::LN_CHAIN_MOVE_ORIGIN, "ln_chain_moves", false),
    (super::LN_CHANNEL_ORIGIN, "ln_channels", false),
    (super::NWC_TRANSACTION_ORIGIN, "nwc_transactions", false),
    (super::PHOENIXD_PAYMENT_ORIGIN, "phoenixd_payments", false),
];

impl SqliteStorage {
    #[doc = "Every connection as it stands now beside the last generation's record of it."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors."]
    pub fn connection_sources(&self) -> Result<Vec<ConnectionSource>, StorageError> {
        read_connection_sources(&self.connection)
    }

    #[doc = "Connections the last generation recorded that no longer exist, with their recorded context."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors."]
    pub fn removed_sources(&self) -> Result<Vec<(ConnectionId, StoredSource)>, StorageError> {
        read_removed_sources(&self.connection)
    }
}

impl SqliteReadView {
    #[doc = "Every connection as it stands in this snapshot beside the last generation's record of it."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors."]
    pub fn connection_sources(&self) -> Result<Vec<ConnectionSource>, StorageError> {
        read_connection_sources(&self.connection)
    }

    #[doc = "Connections the last generation recorded that no longer exist in this snapshot."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors."]
    pub fn removed_sources(&self) -> Result<Vec<(ConnectionId, StoredSource)>, StorageError> {
        read_removed_sources(&self.connection)
    }
}

fn read_connection_sources(connection: &Connection) -> Result<Vec<ConnectionSource>, StorageError> {
    let mut statement = connection
        .prepare_cached(
            "SELECT c.id, c.state = 1, c.data_revision, c.removal_revision, COALESCE(p.revision, 0), COALESCE(g.revision, 0), \
             s.connection_id IS NOT NULL, s.data_revision, s.policy_revision, s.configuration_revision, s.active, s.network, s.included, c.kind IN ('core-ln', 'lnd'), c.kind = 'plugin' \
             FROM connections c \
             LEFT JOIN connection_policies p ON p.connection_id = c.id \
             LEFT JOIN catalogue_connection_configurations g ON g.id = c.id AND g.deleted_revision IS NULL \
             LEFT JOIN generation_sources s ON s.connection_id = c.id ORDER BY c.id",
        )
        .map_err(|error| map_sql_error("reading connection sources", error))?;
    let rows = statement
        .query_map([], |row| {
            let known: bool = row.get(6)?;
            let previous = if known {
                Some(StoredSource {
                    data_revision: row.get(7)?,
                    policy_revision: row.get(8)?,
                    configuration_revision: row.get(9)?,
                    active: row.get(10)?,
                    network: row.get(11)?,
                    included: row.get(12)?,
                })
            } else {
                None
            };
            Ok((
                row.get::<_, Vec<u8>>(0)?,
                row.get::<_, bool>(1)?,
                row.get::<_, u64>(2)?,
                row.get::<_, u64>(3)?,
                row.get::<_, u64>(4)?,
                row.get::<_, u64>(5)?,
                previous,
                (row.get::<_, bool>(13)?, row.get::<_, bool>(14)?),
            ))
        })
        .map_err(|error| map_sql_error("reading connection sources", error))?;
    let mut sources = Vec::new();
    for row in rows {
        let (id, active, data, removal, policy, configuration, previous, (node, plugin)) =
            row.map_err(|error| map_sql_error("reading a connection source", error))?;
        sources.push(ConnectionSource {
            connection_id: decode_connection(&id)?,
            active,
            node,
            plugin,
            data_revision: data,
            removal_revision: removal,
            policy_revision: policy,
            configuration_revision: configuration,
            previous,
        });
    }
    Ok(sources)
}

fn read_removed_sources(
    connection: &Connection,
) -> Result<Vec<(ConnectionId, StoredSource)>, StorageError> {
    let mut statement = connection
        .prepare_cached(
            "SELECT connection_id, data_revision, policy_revision, configuration_revision, active, network, included FROM generation_sources s \
             WHERE NOT EXISTS (SELECT 1 FROM connections c WHERE c.id = s.connection_id)",
        )
        .map_err(|error| map_sql_error("reading removed sources", error))?;
    let rows = statement
        .query_map([], |row| {
            Ok((
                row.get::<_, Vec<u8>>(0)?,
                StoredSource {
                    data_revision: row.get(1)?,
                    policy_revision: row.get(2)?,
                    configuration_revision: row.get(3)?,
                    active: row.get(4)?,
                    network: row.get(5)?,
                    included: row.get(6)?,
                },
            ))
        })
        .map_err(|error| map_sql_error("reading removed sources", error))?;
    let mut removed = Vec::new();
    for row in rows {
        let (id, source) = row.map_err(|error| map_sql_error("reading a removed source", error))?;
        removed.push((decode_connection(&id)?, source));
    }
    Ok(removed)
}

impl SqliteStorage {
    #[doc = "The movements of the connection's archive rows stamped after `revision`. A wallet's transaction movement is"]
    #[doc = "named by its txid alone and every other movement by its origin code followed by its provider id or txid."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors."]
    pub fn movements_stamped_after(
        &self,
        connection_id: ConnectionId,
        revision: u64,
    ) -> Result<Vec<MovementRef>, StorageError> {
        let mut movements = Vec::new();
        for (origin, table, transaction) in MOVEMENT_TABLES {
            let origin_byte = u8::try_from(origin).map_err(StorageError::corrupt_because(
                "movement origin code is out of byte range",
            ))?;
            let key = if transaction { "txid" } else { "provider_id" };
            let prefixed = format!(
                "SELECT m.movement_id FROM {table} t JOIN movements m ON m.connection_id = t.connection_id AND m.movement_id = CAST(?1 || t.{key} AS BLOB) \
                 WHERE t.connection_id = ?2 AND t.revision > ?3"
            );
            let sql = if transaction {
                format!(
                    "SELECT m.movement_id FROM {table} t JOIN movements m ON m.connection_id = t.connection_id AND m.movement_id = t.{key} \
                     WHERE t.connection_id = ?2 AND t.revision > ?3 UNION {prefixed}"
                )
            } else {
                prefixed
            };
            let mut statement = self
                .connection
                .prepare_cached(&sql)
                .map_err(|error| map_sql_error("reading stamped archive rows", error))?;
            let rows = statement
                .query_map(
                    params![
                        [origin_byte].as_slice(),
                        connection_blob(connection_id).to_vec(),
                        revision
                    ],
                    |row| row.get::<_, Vec<u8>>(0),
                )
                .map_err(|error| map_sql_error("reading stamped archive rows", error))?;
            for row in rows {
                movements.push(MovementRef {
                    connection_id,
                    movement_id: row
                        .map_err(|error| map_sql_error("reading a stamped archive row", error))?,
                });
            }
        }
        Ok(movements)
    }

    #[doc = "Every movement of the connection."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors."]
    pub fn movements_of(
        &self,
        connection_id: ConnectionId,
    ) -> Result<Vec<MovementRef>, StorageError> {
        let mut statement = self
            .connection
            .prepare_cached("SELECT movement_id FROM movements WHERE connection_id = ?1")
            .map_err(|error| map_sql_error("reading movements", error))?;
        let rows = statement
            .query_map([connection_blob(connection_id).to_vec()], |row| {
                row.get::<_, Vec<u8>>(0)
            })
            .map_err(|error| map_sql_error("reading movements", error))?;
        let mut movements = Vec::new();
        for row in rows {
            movements.push(MovementRef {
                connection_id,
                movement_id: row.map_err(|error| map_sql_error("reading a movement", error))?,
            });
        }
        Ok(movements)
    }

    #[doc = "The units of the journals the connection has postings in."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors."]
    pub fn journal_units_of_connection(
        &self,
        connection_id: ConnectionId,
    ) -> Result<Vec<(i64, Vec<u8>)>, StorageError> {
        let mut statement = self
            .connection
            .prepare_cached(
                "SELECT DISTINCT j.unit_kind, j.unit_key FROM postings c JOIN journals j ON j.journal_key = c.journal_key WHERE c.instrument_key IN (SELECT instrument_key FROM instruments WHERE connection_id = ?1)",
            )
            .map_err(|error| map_sql_error("reading the journal units of a connection", error))?;
        let rows = statement
            .query_map([connection_blob(connection_id).to_vec()], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, Vec<u8>>(1)?))
            })
            .map_err(|error| map_sql_error("reading the journal units of a connection", error))?;
        rows.map(|row| row.map_err(|error| map_sql_error("reading a journal unit", error)))
            .collect()
    }

    #[doc = "The managed-balance units of the stored journals the connection has postings in and of the stored"]
    #[doc = "issues it raised."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors."]
    pub fn managed_balance_units_of_connection(
        &self,
        connection_id: ConnectionId,
    ) -> Result<Vec<Vec<u8>>, StorageError> {
        let read_error =
            |error| map_sql_error("reading the managed-balance units of a connection", error);
        let mut statement = self
            .connection
            .prepare_cached(
                "SELECT j.unit_key FROM postings c JOIN journals j ON j.journal_key = c.journal_key WHERE j.unit_kind = ?2 AND c.instrument_key IN (SELECT instrument_key FROM instruments WHERE connection_id = ?1) \
                 UNION SELECT unit_key FROM issues WHERE unit_kind = ?2 AND connection_id = ?1",
            )
            .map_err(read_error)?;
        let rows = statement
            .query_map(
                params![
                    connection_blob(connection_id).to_vec(),
                    UNIT_KIND_MANAGED_BALANCE
                ],
                |row| row.get::<_, Vec<u8>>(0),
            )
            .map_err(read_error)?;
        rows.map(|row| row.map_err(read_error)).collect()
    }

    #[doc = "The units of the journals with a posting on `instrument`."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors."]
    pub fn journal_units_of_instrument(
        &self,
        instrument: Instrument,
    ) -> Result<Vec<(i64, Vec<u8>)>, StorageError> {
        let mut statement = self
            .connection
            .prepare_cached(
                "SELECT DISTINCT j.unit_kind, j.unit_key FROM instruments i JOIN postings c ON c.instrument_key = i.instrument_key JOIN journals j ON j.journal_key = c.journal_key WHERE i.connection_id = ?1 AND i.kind = ?2 AND i.provider_key = ?3",
            )
            .map_err(|error| map_sql_error("reading the journal units of an instrument", error))?;
        let rows = statement
            .query_map(
                params![
                    connection_blob(instrument.connection_id()).to_vec(),
                    i64::from(instrument.kind().code()),
                    instrument.provider_key()
                ],
                |row| Ok((row.get::<_, i64>(0)?, row.get::<_, Vec<u8>>(1)?)),
            )
            .map_err(|error| map_sql_error("reading the journal units of an instrument", error))?;
        rows.map(|row| row.map_err(|error| map_sql_error("reading a journal unit", error)))
            .collect()
    }

    #[doc = "The statement events whose current record was written after `revision`, and the statement units"]
    #[doc = "of stored journals and issues whose event is no longer current."]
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
    #[doc = "The statement events of this snapshot stored after `revision`, and the units of statements that no longer exist."]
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
             UNION SELECT unit_key FROM issues i WHERE i.unit_kind = ?2 AND NOT EXISTS (SELECT 1 FROM statement_heads h WHERE h.id = CAST(i.unit_key AS TEXT))",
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
