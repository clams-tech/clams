#![doc = "Stores network-wide sync headers and transaction-specific statement confirmations."]

use crate::api::StorageError;
use crate::codec::{connection_blob, map_sql_error};
use crate::{ChainHeader, ConnectionTransaction};
use bitcoin::hashes::Hash as _;
use clams_ledger::ConnectionId;
use rusqlite::{Transaction, params};
use std::collections::{BTreeMap, BTreeSet};

use super::chain_write::{each, run};

#[derive(Clone, Copy)]
pub(crate) enum HeaderSource {
    Sync,
    Statement,
}

pub(super) fn write(
    transaction: &Transaction<'_>,
    table: &str,
    network: &str,
    writer: ConnectionId,
    source: HeaderSource,
    attached: &[ConnectionTransaction],
    headers: &[ChainHeader],
) -> Result<usize, StorageError> {
    let writer = connection_blob(writer);
    if matches!(source, HeaderSource::Statement) {
        let blocks: BTreeMap<_, _> = headers
            .iter()
            .map(|header| (header.height, header))
            .collect();
        return each(attached, |item| {
            let header = blocks.get(&item.height);
            run(transaction,"storing statement confirmation",
                "UPDATE connection_transactions SET statement_hash=?3,statement_time=?4,
                 revision=(SELECT data_revision+1 FROM root_state WHERE singleton=1) WHERE connection_id=?1 AND txid=?2",
                params![writer,item.txid.to_byte_array(),header.map(|h|h.hash),header.map(|h|h.time)])
        });
    }
    let sql = format!(
        "INSERT INTO {table}(network,height,hash,time,header) VALUES (?1,?2,?3,?4,?5)
         ON CONFLICT(network,height) DO UPDATE SET hash=excluded.hash,time=excluded.time,
         header=COALESCE(excluded.header,CASE WHEN hash=excluded.hash THEN header END)
         WHERE hash IS NOT excluded.hash OR time IS NOT excluded.time
         OR (excluded.header IS NOT NULL AND header IS NOT excluded.header)"
    );
    let mut peers = BTreeSet::new();
    let changed = each(headers, |header| {
        let count = run(
            transaction,
            "storing block coordinates",
            &sql,
            params![
                network,
                header.height,
                header.hash,
                header.time,
                header.header
            ],
        )?;
        if count > 0 {
            let error = |err| map_sql_error("marking statement confirmations changed by sync", err);
            let mut statement = transaction.prepare_cached(
                "UPDATE connection_transactions SET revision=(SELECT data_revision+1 FROM root_state WHERE singleton=1)
                 WHERE height=?1 AND statement_hash IS NOT NULL AND connection_id IN (SELECT id FROM connections WHERE network=?2)
                 RETURNING connection_id").map_err(error)?;
            let owners = statement
                .query_map(params![header.height, network], |row| {
                    row.get::<_, [u8; 16]>(0)
                })
                .map_err(error)?;
            for owner in owners {
                let owner = owner.map_err(error)?;
                if owner != writer {
                    peers.insert(owner);
                }
            }
        }
        Ok(count)
    })?;
    for peer in peers {
        run(
            transaction,
            "marking shared confirmation changes",
            "UPDATE connections SET data_revision=data_revision+1 WHERE id=?1",
            params![peer],
        )?;
    }
    Ok(changed)
}
