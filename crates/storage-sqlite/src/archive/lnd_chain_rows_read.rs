#![doc = "Reads of an LND connection's chain rows: ownership answers, wallet rows, channel pushes and chain transactions."]

use crate::api::StorageError;
use bitcoin::{OutPoint, Txid, hashes::Hash as _};
use clams_ledger::ConnectionId;
use rusqlite::{OptionalExtension as _, params};

use super::{
    lnd_records::{LndInputAssertion, LndOutputAssertion, LndWalletRow},
    lnd_write::{
        INPUT_FOREIGN, INPUT_OWNED, OUTPUT_FOREIGN, OUTPUT_OWNED, OUTPUT_SIDE, WALLET_ROW,
        ownership_id,
    },
};
use crate::SqliteStorage;
use crate::codec::{connection_blob, map_sql_error};

impl SqliteStorage {
    #[doc = "Reads every output ownership answer of a connection, ordered by transaction and output."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors or malformed stored rows."]
    pub fn lnd_output_assertions(
        &self,
        connection_id: ConnectionId,
    ) -> Result<Vec<LndOutputAssertion>, StorageError> {
        Ok(self
            .lnd_ownership(connection_id, OUTPUTS, &[], None)?
            .into_iter()
            .map(output_assertion)
            .collect())
    }

    #[doc = "Pages retained output ownership after a native outpoint."]
    #[doc = "# Errors"]
    #[doc = "Rejects invalid page sizes and returns archive failures."]
    pub fn lnd_output_assertions_page(
        &self,
        connection: ConnectionId,
        after: Option<OutPoint>,
        limit: usize,
    ) -> Result<Vec<LndOutputAssertion>, StorageError> {
        let from = after.map_or_else(Vec::new, |point| {
            let mut successor = ownership_id(point.txid.to_byte_array(), OUTPUT_SIDE, point.vout);
            successor.push(0);
            successor
        });
        Ok(self
            .lnd_ownership(
                connection,
                OUTPUTS,
                &from,
                Some(super::chain_read::page_limit(limit)?),
            )?
            .into_iter()
            .map(output_assertion)
            .collect())
    }

    #[doc = "Reads one retained output ownership fact."]
    #[doc = "# Errors"]
    #[doc = "Returns archive failures."]
    pub fn lnd_output_assertion(
        &self,
        connection: ConnectionId,
        point: OutPoint,
    ) -> Result<Option<LndOutputAssertion>, StorageError> {
        let read = |error| map_sql_error("reading LND ownership assertion", error);
        self.connection
            .prepare_cached(
                "SELECT txid, vout, kind, height FROM ln_chain_moves \
                 WHERE connection_id = ?1 AND provider_id = ?2 AND kind IN (?3, ?4)",
            )
            .map_err(read)?
            .query_row(
                params![
                    connection_blob(connection),
                    ownership_id(point.txid.to_byte_array(), OUTPUT_SIDE, point.vout),
                    OUTPUTS.foreign,
                    OUTPUTS.owned
                ],
                |row| ownership_row(row, OUTPUTS),
            )
            .optional()
            .map_err(read)
            .map(|found| found.map(output_assertion))
    }

    #[doc = "Reads every input ownership answer of a connection, ordered by transaction and input."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors or malformed stored rows."]
    pub fn lnd_input_assertions(
        &self,
        connection_id: ConnectionId,
    ) -> Result<Vec<LndInputAssertion>, StorageError> {
        Ok(self
            .lnd_ownership(connection_id, INPUTS, &[], None)?
            .into_iter()
            .map(|(txid, vin, owned, height)| LndInputAssertion {
                txid,
                vin,
                owned,
                height,
            })
            .collect())
    }

    #[doc = "Reads one side's ownership rows at or after the key `from` in key order, which is `(txid, index)` order."]
    fn lnd_ownership(
        &self,
        connection_id: ConnectionId,
        side: Side,
        from: &[u8],
        limit: Option<i64>,
    ) -> Result<Vec<(Txid, u32, bool, u32)>, StorageError> {
        let read = |error| map_sql_error("reading LND ownership assertions", error);
        let mut statement = self
            .connection
            .prepare_cached(
                "SELECT txid, vout, kind, height FROM ln_chain_moves \
                 WHERE connection_id = ?1 AND provider_id >= ?2 AND kind IN (?3, ?4) \
                 ORDER BY provider_id LIMIT COALESCE(?5, -1)",
            )
            .map_err(read)?;
        let rows = statement
            .query_map(
                params![
                    connection_blob(connection_id),
                    from,
                    side.foreign,
                    side.owned,
                    limit
                ],
                |row| ownership_row(row, side),
            )
            .map_err(read)?;
        rows.map(|row| row.map_err(read)).collect()
    }

    #[doc = "Reads the opening push of every stored channel that has one, by provider id."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors or malformed stored rows."]
    pub fn lnd_channel_pushes(
        &self,
        connection_id: ConnectionId,
    ) -> Result<Vec<(Vec<u8>, u64)>, StorageError> {
        let read = |error| map_sql_error("reading LND channel pushes", error);
        let mut statement = self
            .connection
            .prepare_cached(
                "SELECT provider_id, push_sat FROM ln_channels WHERE connection_id = ?1 AND push_sat IS NOT NULL \
                 ORDER BY provider_id",
            )
            .map_err(read)?;
        let rows = statement
            .query_map(params![connection_blob(connection_id)], |row| {
                Ok((row.get::<_, Vec<u8>>(0)?, row.get::<_, i64>(1)?))
            })
            .map_err(read)?;
        rows.map(|row| {
            let (provider_id, push) = row.map_err(read)?;
            u64::try_from(push)
                .map(|push| (provider_id, push))
                .map_err(|error| {
                    StorageError::Corruption(format!("stored channel push is invalid: {error}"))
                })
        })
        .collect()
    }

    #[doc = "Reads the output `txid:vout` as a chain source reported it with a spending transaction."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors or malformed stored rows."]
    pub fn chain_prevout(
        &self,
        network: bitcoin::Network,
        txid: Txid,
        vout: u32,
    ) -> Result<Option<(u64, Vec<u8>)>, StorageError> {
        let read = |error| map_sql_error("reading chain prevout", error);
        self.connection
            .prepare_cached(
                "SELECT value, script FROM chain_prevouts WHERE network = ?1 AND txid = ?2 AND vout = ?3 AND native_asset IS NULL",
            )
            .map_err(read)?
            .query_row(
                params![network.to_string(), txid.to_byte_array(), vout],
                |row| Ok((row.get::<_, i64>(0)?, row.get::<_, Vec<u8>>(1)?)),
            )
            .optional()
            .map_err(read)?
            .map(|(value, script)| {
                let value = u64::try_from(value).map_err(StorageError::corrupt_because(
                    "stored chain prevout value is negative",
                ))?;
                Ok::<_, StorageError>((value, script))
            })
            .transpose()
    }

    #[doc = "Reads the block, time, and raw payload answers of every wallet transaction of a connection."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors or malformed stored rows."]
    pub fn lnd_wallet_rows(
        &self,
        connection_id: ConnectionId,
    ) -> Result<Vec<LndWalletRow>, StorageError> {
        let read = |error| map_sql_error("reading LND wallet rows", error);
        let mut statement = self
            .connection
            .prepare_cached(
                "SELECT txid, height, occurred_at, block_hash, record FROM ln_chain_moves \
                 WHERE connection_id = ?1 AND kind = ?2 ORDER BY provider_id",
            )
            .map_err(read)?;
        let mut rows = statement
            .query(params![connection_blob(connection_id), WALLET_ROW])
            .map_err(read)?;
        collect_wallet_rows(&mut rows, read)
    }

    #[doc = "Reads up to `limit` wallet transaction rows of a connection ordered by `provider_id`, after `after` when given."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects a `limit` of zero or above [`MAX_LND_PAGE_ROWS`], and fails on database errors or malformed stored rows."]
    pub fn lnd_wallet_rows_page(
        &self,
        connection_id: ConnectionId,
        after: Option<Txid>,
        limit: usize,
    ) -> Result<Vec<LndWalletRow>, StorageError> {
        let limit = super::chain_read::page_limit(limit)?;
        let after_bytes = after
            .map(|txid| txid.to_byte_array().to_vec())
            .unwrap_or_default();
        let read = |error| map_sql_error("reading LND wallet rows page", error);
        let mut statement = self
            .connection
            .prepare_cached(
                "SELECT txid, height, occurred_at, block_hash, record FROM ln_chain_moves \
                 WHERE connection_id = ?1 AND kind = ?2 AND provider_id > ?3 ORDER BY provider_id LIMIT ?4",
            )
            .map_err(read)?;
        let mut rows = statement
            .query(params![
                connection_blob(connection_id),
                WALLET_ROW,
                after_bytes,
                limit
            ])
            .map_err(read)?;
        collect_wallet_rows(&mut rows, read)
    }

    #[doc = "Lists the connection's attached transactions confirmed at or above `height`."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors or malformed stored rows."]
    pub fn lnd_transactions_from(
        &self,
        connection_id: ConnectionId,
        height: u32,
    ) -> Result<Vec<Txid>, StorageError> {
        let mut statement = self
            .connection
            .prepare_cached(
                "SELECT txid FROM connection_transactions WHERE connection_id = ?1 AND height >= ?2",
            )
            .map_err(|error| map_sql_error("reading attached transactions", error))?;
        let rows = statement
            .query_map(params![connection_blob(connection_id), height], |row| {
                row.get::<_, [u8; 32]>(0)
            })
            .map_err(|error| map_sql_error("reading attached transactions", error))?;
        rows.map(|row| {
            row.map(Txid::from_byte_array)
                .map_err(|error| map_sql_error("reading attached transactions", error))
        })
        .collect()
    }
}

#[doc = "One side of the ownership rows: its foreign and owned row kinds."]
#[derive(Clone, Copy)]
struct Side {
    foreign: i64,
    owned: i64,
}

const OUTPUTS: Side = Side {
    foreign: OUTPUT_FOREIGN,
    owned: OUTPUT_OWNED,
};

const INPUTS: Side = Side {
    foreign: INPUT_FOREIGN,
    owned: INPUT_OWNED,
};

fn ownership_row(row: &rusqlite::Row<'_>, side: Side) -> rusqlite::Result<(Txid, u32, bool, u32)> {
    Ok((
        Txid::from_byte_array(row.get(0)?),
        row.get(1)?,
        row.get::<_, i64>(2)? == side.owned,
        row.get(3)?,
    ))
}

fn output_assertion((txid, vout, owned, height): (Txid, u32, bool, u32)) -> LndOutputAssertion {
    LndOutputAssertion {
        txid,
        vout,
        owned,
        height,
    }
}

fn collect_wallet_rows(
    rows: &mut rusqlite::Rows<'_>,
    read: fn(rusqlite::Error) -> StorageError,
) -> Result<Vec<LndWalletRow>, StorageError> {
    let mut found = Vec::new();
    while let Some(row) = rows.next().map_err(read)? {
        let timestamp: i64 = row.get(2).map_err(read)?;
        let block_hash: Option<[u8; 32]> = row.get(3).map_err(read)?;
        let record_bytes: Vec<u8> = row.get(4).map_err(read)?;
        found.push(LndWalletRow {
            txid: Txid::from_byte_array(row.get(0).map_err(read)?),
            height: row.get(1).map_err(read)?,
            block_hash,
            timestamp: Some(timestamp)
                .filter(|time| *time > 0)
                .map(i64::unsigned_abs),
            record: super::lnd_records_read::decode_record(&record_bytes)?,
        });
    }
    Ok(found)
}
