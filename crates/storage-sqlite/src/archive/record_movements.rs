#![doc = "Thin movements and their link keys derived from archived Lightning, NWC, phoenixd and Liquid records, with the origin codes of each record kind."]

use crate::api::StorageError;
use clams_ledger::ConnectionId;
use rusqlite::params;

use super::movements::MovementLinkKind;
use crate::SqliteStorage;
use crate::codec::{connection_blob, map_sql_error};
use crate::write::{begin_scoped, commit_traced};

#[doc = "Which archive tables a connection's thin movements are read from."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RecordMovementSource<'a> {
    #[doc = "A Lightning node: its `ln_*` records and its node wallet transactions, whose block times come from `chain_headers` of `network`."]
    LightningNode {
        #[doc = "Network name the node's chain checkpoints were written under."]
        network: &'a str,
    },
    #[doc = "A Nostr Wallet Connect wallet: its `nwc_transactions`."]
    Nwc,
    #[doc = "A Phoenixd node: its `phoenixd_payments`."]
    Phoenixd,
    #[doc = "A Liquid wallet: its `connection_transactions`, with block times from `liquid_headers` of `network`."]
    Liquid {
        #[doc = "Network name the Liquid checkpoints were written under."]
        network: &'a str,
    },
}

#[doc = "Origin code of a Lightning invoice; its origin id is the provider id."]
pub const LN_INVOICE_ORIGIN: u32 = 2;
#[doc = "Origin code of a Lightning payment; its origin id is the provider id."]
pub const LN_PAYMENT_ORIGIN: u32 = 3;
#[doc = "Origin code of a Lightning forward; its origin id is the provider id."]
pub const LN_FORWARD_ORIGIN: u32 = 4;
#[doc = "Origin code of a Core Lightning channel movement; its origin id is the provider id."]
pub const LN_CHANNEL_MOVE_ORIGIN: u32 = 5;
#[doc = "Origin code of a Lightning node's chain movement; its origin id is the provider id."]
pub const LN_CHAIN_MOVE_ORIGIN: u32 = 6;
#[doc = "Origin code of a Lightning channel; its origin id is the provider id. Channels carry no time, so their `occurred_at` is zero."]
pub const LN_CHANNEL_ORIGIN: u32 = 7;
#[doc = "Origin code of a Nostr Wallet Connect transaction; its origin id is the provider id."]
pub const NWC_TRANSACTION_ORIGIN: u32 = 8;
#[doc = "Origin code of a Phoenixd payment; its origin id is the provider id."]
pub const PHOENIXD_PAYMENT_ORIGIN: u32 = 9;

const CHAIN_ORIGIN: u32 = super::movements::ONCHAIN_TRANSACTION_ORIGIN;
mod hash_keys;
mod indexes;
use hash_keys::write_hash_keys;
pub use hash_keys::{AmpInvoice, PaymentHashKeyFormat, PaymentHashKeys, RecordKeyOverride};

const TXID: u32 = MovementLinkKind::Txid.code();
const PAYMENT_HASH: u32 = MovementLinkKind::PaymentHash.code();

struct Key {
    kind: u32,
    value: &'static str,
    filter: &'static str,
}

struct Part {
    origin: u32,
    table: &'static str,
    time: &'static str,
    hashed: bool,
    keys: &'static [Key],
}

const INVOICES: Part = Part {
    origin: LN_INVOICE_ORIGIN,
    table: "ln_invoices",
    time: "COALESCE(settled_at, created_at)",
    hashed: true,
    keys: &[],
};
const PAYMENTS: Part = Part {
    origin: LN_PAYMENT_ORIGIN,
    table: "ln_payments",
    time: "COALESCE(completed_at, created_at)",
    hashed: true,
    keys: &[],
};
const FORWARDS: Part = Part {
    origin: LN_FORWARD_ORIGIN,
    table: "ln_forwards",
    time: "COALESCE(resolved_at, received_at)",
    hashed: false,
    keys: &[],
};
const CHANNEL_MOVES: Part = Part {
    origin: LN_CHANNEL_MOVE_ORIGIN,
    table: "ln_channel_moves",
    time: "occurred_at",
    hashed: true,
    keys: &[],
};
const CHAIN_MOVES: Part = Part {
    origin: LN_CHAIN_MOVE_ORIGIN,
    table: "ln_chain_moves",
    time: "occurred_at",
    hashed: false,
    keys: &[Key {
        kind: TXID,
        value: "txid",
        filter: "txid IS NOT NULL",
    }],
};
const CHANNELS: Part = Part {
    origin: LN_CHANNEL_ORIGIN,
    table: "ln_channels",
    time: "0",
    hashed: false,
    keys: &[
        Key {
            kind: TXID,
            value: "funding_txid",
            filter: "funding_txid IS NOT NULL",
        },
        Key {
            kind: TXID,
            value: "closing_txid",
            filter: "closing_txid IS NOT NULL",
        },
    ],
};
const NWC: Part = Part {
    origin: NWC_TRANSACTION_ORIGIN,
    table: "nwc_transactions",
    time: "COALESCE(settled_at, created_at)",
    hashed: true,
    keys: &[],
};
const PHOENIXD: Part = Part {
    origin: PHOENIXD_PAYMENT_ORIGIN,
    table: "phoenixd_payments",
    time: "COALESCE(completed_at, created_at)",
    hashed: true,
    keys: &[],
};

const LIGHTNING_PARTS: [&Part; 6] = [
    &INVOICES,
    &PAYMENTS,
    &FORWARDS,
    &CHANNEL_MOVES,
    &CHAIN_MOVES,
    &CHANNELS,
];

fn parts(source: RecordMovementSource<'_>) -> Vec<&'static Part> {
    match source {
        RecordMovementSource::LightningNode { .. } => LIGHTNING_PARTS.to_vec(),
        RecordMovementSource::Nwc => vec![&NWC],
        RecordMovementSource::Phoenixd => vec![&PHOENIXD],
        RecordMovementSource::Liquid { .. } => Vec::new(),
    }
}

fn movement_id(part: &Part) -> Result<String, StorageError> {
    let origin = u8::try_from(part.origin).map_err(StorageError::corrupt_because(
        "movement origin code is out of byte range",
    ))?;
    Ok(format!("CAST(x'{origin:02x}' || provider_id AS BLOB)"))
}

fn chain_header_table(source: RecordMovementSource<'_>) -> Option<(&'static str, &str)> {
    match source {
        RecordMovementSource::LightningNode { network } => Some(("chain_headers", network)),
        RecordMovementSource::Liquid { network } => Some(("liquid_headers", network)),
        RecordMovementSource::Nwc | RecordMovementSource::Phoenixd => None,
    }
}

impl SqliteStorage {
    #[doc = "The provider ids of the connection's invoices stamped after `revision`."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors."]
    pub fn stamped_invoice_ids(
        &self,
        connection_id: ConnectionId,
        revision: u64,
    ) -> Result<Vec<Vec<u8>>, StorageError> {
        let mut statement = self
            .connection
            .prepare_cached(
                "SELECT provider_id FROM ln_invoices WHERE connection_id = ?1 AND revision > ?2",
            )
            .map_err(|error| map_sql_error("reading stamped invoices", error))?;
        let rows = statement
            .query_map(params![connection_blob(connection_id), revision], |row| {
                row.get::<_, Vec<u8>>(0)
            })
            .map_err(|error| map_sql_error("reading stamped invoices", error))?;
        rows.map(|row| row.map_err(|error| map_sql_error("reading a stamped invoice", error)))
            .collect()
    }

    #[doc = "Rewrites the connection's thin movements and link keys from its archive tables: all of them when"]
    #[doc = "`stamped_after` is `None`, and otherwise only those of the rows stamped after that revision, whose"]
    #[doc = "movements and link keys are replaced. Rows the archive no longer holds are removed only by the full"]
    #[doc = "rewrite."]
    #[doc = ""]
    #[doc = "Every record row is one movement. Link keys are the payment hash, keyed by `hashes`, and the"]
    #[doc = "transaction ids (funding, closing, or the transaction a chain move names) the typed columns"]
    #[doc = "hold. Node wallet and Liquid transactions are movements keyed by txid and timed by their"]
    #[doc = "block header."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors."]
    pub fn prepare_record_movements(
        &mut self,
        connection_id: ConnectionId,
        source: RecordMovementSource<'_>,
        hashes: PaymentHashKeys<'_>,
        stamped_after: Option<u64>,
    ) -> Result<(), StorageError> {
        let connection = connection_blob(connection_id).to_vec();
        let transaction = begin_scoped(&mut self.connection, "storing record movements")?;
        let stamp = Stamp {
            connection,
            after: stamped_after.unwrap_or(0),
        };
        if stamped_after.is_some() {
            delete_stamped(&transaction, source, &stamp)?;
        } else if has_movements(&transaction, &stamp.connection)? {
            transaction
                .execute(
                    "DELETE FROM movement_link_keys WHERE movement_key IN \
                     (SELECT movement_key FROM movements WHERE connection_id = ?1)",
                    params![stamp.connection],
                )
                .map_err(|error| map_sql_error("clearing movement link keys", error))?;
            transaction
                .execute(
                    "DELETE FROM movements WHERE connection_id = ?1",
                    params![stamp.connection],
                )
                .map_err(|error| map_sql_error("clearing movements", error))?;
        }
        for part in parts(source) {
            write_part(&transaction, part, &stamp)?;
            if part.hashed {
                write_hash_keys(&transaction, part, &stamp, hashes)?;
            }
        }
        if let Some((headers, network)) = chain_header_table(source) {
            write_chain_part(&transaction, headers, network, &stamp)?;
        }
        commit_traced(transaction, 1)
            .map_err(|error| map_sql_error("committing record movements", error))
    }
}

struct Stamp {
    connection: Vec<u8>,
    after: u64,
}

fn has_movements(
    transaction: &rusqlite::Connection,
    connection: &[u8],
) -> Result<bool, StorageError> {
    transaction
        .prepare_cached("SELECT 1 FROM movements WHERE connection_id = ?1 LIMIT 1")
        .and_then(|mut statement| statement.exists(params![connection]))
        .map_err(|error| map_sql_error("checking stored movements", error))
}

fn delete_stamped(
    transaction: &rusqlite::Connection,
    source: RecordMovementSource<'_>,
    stamp: &Stamp,
) -> Result<(), StorageError> {
    let mut stamped = Vec::new();
    for part in parts(source) {
        stamped.push((movement_id(part)?, part.table));
    }
    if chain_header_table(source).is_some() {
        let origin = u8::try_from(CHAIN_ORIGIN).map_err(StorageError::corrupt_because(
            "chain origin code is out of byte range",
        ))?;
        stamped.push((
            format!("CAST(x'{origin:02x}' || txid AS BLOB)"),
            "connection_transactions",
        ));
    }
    for (id, table) in stamped {
        transaction
            .execute(
                &format!(
                    "DELETE FROM movement_link_keys WHERE movement_key IN \
                     (SELECT movement_key FROM movements WHERE connection_id = ?1 AND movement_id IN \
                      (SELECT {id} FROM {table} WHERE connection_id = ?1 AND revision > ?2))"
                ),
                params![stamp.connection, stamp.after],
            )
            .map_err(|error| map_sql_error("clearing stamped movement link keys", error))?;
        transaction
            .execute(
                &format!(
                    "DELETE FROM movements WHERE connection_id = ?1 AND movement_id IN \
                     (SELECT {id} FROM {table} WHERE connection_id = ?1 AND revision > ?2)"
                ),
                params![stamp.connection, stamp.after],
            )
            .map_err(|error| map_sql_error("clearing stamped movements", error))?;
    }
    Ok(())
}

fn write_part(
    transaction: &rusqlite::Connection,
    part: &Part,
    stamp: &Stamp,
) -> Result<(), StorageError> {
    let id = movement_id(part)?;
    transaction
        .execute(
            &format!(
                "INSERT INTO movements(connection_id, movement_id, origin_kind, origin_prefixed, origin_override, \
                 occurred_at) \
                 SELECT connection_id, {id}, {}, 1, NULL, {} FROM {} WHERE connection_id = ?1 AND revision > ?2",
                part.origin, part.time, part.table
            ),
            params![stamp.connection, stamp.after],
        )
        .map_err(|error| map_sql_error("storing record movements", error))?;
    for key in part.keys {
        transaction
            .execute(
                &format!(
                    "INSERT OR IGNORE INTO movement_link_keys(movement_key, key_kind, key) \
                     SELECT m.movement_key, {}, s.value FROM \
                     (SELECT connection_id AS owner, {id} AS mid, {} AS value FROM {} \
                      WHERE connection_id = ?1 AND revision > ?2 AND {}) s \
                     JOIN movements m ON m.connection_id = s.owner AND m.movement_id = s.mid",
                    key.kind, key.value, part.table, key.filter
                ),
                params![stamp.connection, stamp.after],
            )
            .map_err(|error| map_sql_error("storing record link keys", error))?;
    }
    Ok(())
}

fn write_chain_part(
    transaction: &rusqlite::Connection,
    headers: &str,
    network: &str,
    stamp: &Stamp,
) -> Result<(), StorageError> {
    let origin = u8::try_from(CHAIN_ORIGIN).map_err(StorageError::corrupt_because(
        "chain origin code is out of byte range",
    ))?;
    let id = format!("CAST(x'{origin:02x}' || ct.txid AS BLOB)");
    transaction
        .execute(
            &format!(
                "INSERT INTO movements(connection_id, movement_id, origin_kind, origin_prefixed, origin_override, \
                 occurred_at) \
                 SELECT ct.connection_id, {id}, {CHAIN_ORIGIN}, 1, NULL, COALESCE(h.time, ct.statement_time, 0) \
                 FROM connection_transactions ct \
                 LEFT JOIN {headers} h ON h.network = ?3 AND h.height = ct.height \
                 WHERE ct.connection_id = ?1 AND ct.revision > ?2"
            ),
            params![stamp.connection, stamp.after, network],
        )
        .map_err(|error| map_sql_error("storing node transaction movements", error))?;
    transaction
        .execute(
            &format!(
                "INSERT OR IGNORE INTO movement_link_keys(movement_key, key_kind, key) \
                 SELECT m.movement_key, {TXID}, ct.txid FROM connection_transactions ct \
                 JOIN movements m ON m.connection_id = ct.connection_id AND m.movement_id = {id} \
                 WHERE ct.connection_id = ?1 AND ct.revision > ?2"
            ),
            params![stamp.connection, stamp.after],
        )
        .map_err(|error| map_sql_error("storing node transaction link keys", error))?;
    Ok(())
}
