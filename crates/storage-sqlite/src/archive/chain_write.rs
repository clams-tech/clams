#![doc = r" Writes of a chain checkpoint's rows, cursors and removals."]

use std::collections::HashSet;

use crate::api::StorageError;
use bitcoin::{Txid, hashes::Hash as _};
use clams_ledger::ConnectionId;
use rusqlite::{Params, Transaction, params};

use super::{
    chain_checkpoint::{
        ChainCheckpoint, ConnectionTransaction, FrontierUpdate, ScanCompletion, SourceCursor,
        WatchedScript,
    },
    cursor::upsert_cursor,
    full_pass::{FullPass, remove_unreturned, restamp_through},
};
use crate::codec::{connection_blob, map_sql_error};
use crate::write::to_sql_u64;

use super::HeaderSource;

pub(super) fn run(
    transaction: &Transaction<'_>,
    operation: &'static str,
    sql: &str,
    values: impl Params,
) -> Result<usize, StorageError> {
    transaction
        .prepare_cached(sql)
        .and_then(|mut statement| statement.execute(values))
        .map_err(|error| map_sql_error(operation, error))
}

pub(super) fn each<T>(
    items: &[T],
    mut write: impl FnMut(&T) -> Result<usize, StorageError>,
) -> Result<usize, StorageError> {
    items.iter().map(&mut write).sum()
}

#[doc = "Stamps the connection's `removal_revision` with the checkpoint's root revision when it deleted archive rows."]
pub(super) fn record_removals(
    transaction: &Transaction<'_>,
    connection: [u8; 16],
    removed: usize,
) -> Result<(), StorageError> {
    if removed == 0 {
        return Ok(());
    }
    run(
        transaction,
        "recording archive row removals",
        "UPDATE connections SET removal_revision = (SELECT data_revision + 1 FROM root_state WHERE singleton = 1) WHERE id = ?1",
        params![connection],
    )
    .map(drop)
}

#[doc = "Deletes rows of the selected record family whose `provider_id` is absent from `keep`,"]
#[doc = "so a complete current-state snapshot removes only what the source stopped reporting."]
pub(super) fn remove_unlisted(
    transaction: &Transaction<'_>,
    kind: super::LndRecordKind,
    connection: [u8; 16],
    keep: &HashSet<Vec<u8>>,
) -> Result<usize, StorageError> {
    let (table, column, scope) = super::lnd_records_read::record_table(kind);
    let stored = transaction
        .prepare_cached(&format!(
            "SELECT provider_id FROM {table} WHERE connection_id = ?1 AND (?2 IS NULL OR {column} = ?2)"
        ))
        .and_then(|mut statement| {
            statement
                .query_map(params![connection, scope], |row| row.get::<_, Vec<u8>>(0))
                .and_then(Iterator::collect::<Result<Vec<_>, _>>)
        })
        .map_err(|error| map_sql_error("listing stored snapshot rows", error))?;
    stored
        .into_iter()
        .filter(|id| !keep.contains(id))
        .map(|id| super::lnd_htlc_write::remove_record(transaction, kind, connection, &id))
        .sum()
}

#[doc = "Deletes the row of `table` keyed by `provider_id` when one is stored, stamps the removal, and"]
#[doc = "returns how many rows it deleted."]
pub(super) fn remove_row(
    transaction: &Transaction<'_>,
    table: &'static str,
    connection: [u8; 16],
    provider_id: &[u8],
) -> Result<usize, StorageError> {
    let removed = run(
        transaction,
        "removing archive row",
        &format!("DELETE FROM {table} WHERE connection_id = ?1 AND provider_id = ?2"),
        params![connection, provider_id],
    )?;
    record_removals(transaction, connection, removed)?;
    Ok(removed)
}

#[doc = "Writes every fact of `checkpoint` and returns the number of rows changed."]
pub(super) fn write_all(
    transaction: &Transaction<'_>,
    checkpoint: &ChainCheckpoint,
) -> Result<usize, StorageError> {
    let records = write_records(transaction, checkpoint, HeaderSource::Sync)?;
    let cursors = write_cursors(transaction, checkpoint.connection_id, &checkpoint.cursors)?;
    let removed = remove_unreturned(
        transaction,
        connection_blob(checkpoint.connection_id),
        checkpoint.full_pass,
    )?;
    Ok([records, cursors, removed]
        .into_iter()
        .fold(0, usize::saturating_add))
}

#[doc = "Stores `cursors` and returns how many changed."]
pub(super) fn write_cursors(
    transaction: &Transaction<'_>,
    connection_id: ConnectionId,
    cursors: &[SourceCursor],
) -> Result<usize, StorageError> {
    each(cursors, |cursor| {
        upsert_cursor(transaction, connection_id, cursor)
    })
}

#[doc = "Writes every fact of `checkpoint` except its cursors and returns the number of rows changed."]
pub(super) fn write_records(
    transaction: &Transaction<'_>,
    checkpoint: &ChainCheckpoint,
    source: HeaderSource,
) -> Result<usize, StorageError> {
    let connection = write_connection_part(
        transaction,
        checkpoint.connection_id,
        &ConnectionFacts {
            removed: &checkpoint.removed_transactions,
            attached: &checkpoint.connection_transactions,
            scripts: &checkpoint.watched_scripts,
            scripts_table: "watched_scripts",
            cursors: &[],
            frontier: checkpoint.frontier.as_ref(),
            completion: checkpoint.completion,
            full_pass: checkpoint.full_pass,
        },
    )?;
    let chain = write_chain_facts(transaction, checkpoint, source)?;
    Ok(chain.saturating_add(connection))
}

#[doc = "Retains statement transaction membership and marks it changed for incremental journal processing."]
pub(crate) fn write_statement_records(
    transaction: &Transaction<'_>,
    checkpoint: &ChainCheckpoint,
) -> Result<usize, StorageError> {
    write_records(transaction, checkpoint, HeaderSource::Statement)
}

#[doc = "The connection-keyed facts of a checkpoint, shared by every archive kind."]
pub(super) struct ConnectionFacts<'a> {
    pub(super) removed: &'a [Txid],
    pub(super) attached: &'a [ConnectionTransaction],
    pub(super) scripts: &'a [WatchedScript],
    pub(super) scripts_table: &'static str,
    pub(super) cursors: &'a [SourceCursor],
    pub(super) frontier: Option<&'a FrontierUpdate>,
    pub(super) completion: Option<ScanCompletion>,
    pub(super) full_pass: Option<FullPass>,
}

#[doc = "Writes the connection-keyed facts and returns the number of rows changed."]
pub(super) fn write_connection_part(
    transaction: &Transaction<'_>,
    connection_id: ConnectionId,
    facts: &ConnectionFacts<'_>,
) -> Result<usize, StorageError> {
    let connection = write_connection_facts(transaction, connection_id, facts)?;
    let cursors = write_cursors(transaction, connection_id, facts.cursors)?;
    let frontier = facts.frontier.map_or(Ok(0), |frontier| {
        write_frontier(transaction, connection_id, frontier)
    })?;
    let completion = facts.completion.map_or(Ok(0), |completion| {
        write_completion(transaction, connection_id, completion.completed_at)
    })?;
    Ok([connection, cursors, frontier, completion]
        .into_iter()
        .fold(0, usize::saturating_add))
}

fn write_chain_facts(
    transaction: &Transaction<'_>,
    checkpoint: &ChainCheckpoint,
    source: HeaderSource,
) -> Result<usize, StorageError> {
    let network = checkpoint.network.to_string();
    let transactions = each(&checkpoint.transactions, |item| {
        run(
            transaction,
            "storing chain transaction",
            "INSERT OR IGNORE INTO chain_transactions(network, txid, tx) VALUES(?1, ?2, ?3)",
            params![network, item.txid.to_byte_array(), item.bytes],
        )
    })?;
    let headers = super::header_write::write(
        transaction,
        "chain_headers",
        &network,
        checkpoint.connection_id,
        source,
        &checkpoint.connection_transactions,
        &checkpoint.headers,
    )?;
    let prevouts = each(&checkpoint.prevouts, |item| {
        run(
            transaction,
            "storing chain prevout",
            "INSERT INTO chain_prevouts(network, txid, vout, value, script) VALUES(?1, ?2, ?3, ?4, ?5) \
             ON CONFLICT(network, txid, vout) DO UPDATE SET value = excluded.value, script = excluded.script \
             WHERE value IS NOT excluded.value OR script IS NOT excluded.script",
            params![
                network,
                item.txid.to_byte_array(),
                item.vout,
                to_sql_u64(item.value, "chain prevout value")?,
                item.script
            ],
        )
    })?;
    Ok([transactions, headers, prevouts]
        .into_iter()
        .fold(0, usize::saturating_add))
}

fn write_connection_facts(
    transaction: &Transaction<'_>,
    connection_id: ConnectionId,
    facts: &ConnectionFacts<'_>,
) -> Result<usize, StorageError> {
    let connection = connection_blob(connection_id);
    let restamp = restamp_through(facts.full_pass)?;
    let removed = each(facts.removed, |txid| {
        run(
            transaction,
            "detaching connection transaction",
            "DELETE FROM connection_transactions WHERE connection_id = ?1 AND txid = ?2",
            params![connection, txid.to_byte_array()],
        )
    })?;
    record_removals(transaction, connection, removed)?;
    let scripts = each(facts.scripts, |item| {
        run(
            transaction,
            "storing watched script",
            &format!(
                "INSERT INTO {}(connection_id, member, idx, script_hash, script, status) VALUES(?1, ?2, ?3, ?4, ?5, ?6) \
                 ON CONFLICT(connection_id, member, idx) DO UPDATE SET script_hash = excluded.script_hash, script = excluded.script, status = excluded.status \
                 WHERE script_hash IS NOT excluded.script_hash OR script IS NOT excluded.script OR status IS NOT excluded.status",
                facts.scripts_table
            ),
            params![
                connection,
                item.member,
                item.index,
                item.script_hash,
                item.script,
                item.status
            ],
        )
    })?;
    let attached = each(facts.attached, |item| {
        run(
            transaction,
            "attaching connection transaction",
            "INSERT INTO connection_transactions(connection_id, txid, height, revision) VALUES(?1, ?2, ?3, (SELECT data_revision + 1 FROM root_state WHERE singleton = 1)) \
             ON CONFLICT(connection_id, txid) DO UPDATE SET height = excluded.height, revision = excluded.revision, \
             statement_hash = CASE WHEN height = excluded.height THEN statement_hash END, \
             statement_time = CASE WHEN height = excluded.height THEN statement_time END \
             WHERE height IS NOT excluded.height OR ?4 OR connection_transactions.revision <= ?5",
            params![
                connection,
                item.txid.to_byte_array(),
                item.height,
                scripts > 0,
                restamp
            ],
        )
    })?;
    Ok([removed, attached, scripts]
        .into_iter()
        .fold(0, usize::saturating_add))
}

fn write_frontier(
    transaction: &Transaction<'_>,
    connection_id: ConnectionId,
    frontier: &FrontierUpdate,
) -> Result<usize, StorageError> {
    let connection = connection_blob(connection_id);
    let tip_height = frontier.tip.map(|tip| tip.height);
    let tip_hash = frontier.tip.map(|tip| tip.hash);
    let header = run(
        transaction,
        "storing scan frontier",
        "INSERT INTO scan_frontier(connection_id, tip_height, tip_hash, coverage, stop_reason) VALUES(?1, ?2, ?3, ?4, ?5) \
         ON CONFLICT(connection_id) DO UPDATE SET tip_height = excluded.tip_height, tip_hash = excluded.tip_hash, \
         coverage = excluded.coverage, stop_reason = excluded.stop_reason, \
         completed_at = CASE WHEN excluded.coverage = 2 THEN scan_frontier.completed_at ELSE NULL END \
         WHERE scan_frontier.tip_height IS NOT excluded.tip_height OR scan_frontier.tip_hash IS NOT excluded.tip_hash \
         OR scan_frontier.coverage IS NOT excluded.coverage OR scan_frontier.stop_reason IS NOT excluded.stop_reason",
        params![
            connection,
            tip_height,
            tip_hash,
            frontier.coverage.code(),
            frontier.stop_reason.code()
        ],
    )?;
    let members = each(&frontier.members, |member| {
        run(
            transaction,
            "storing scan frontier member",
            "INSERT INTO scan_frontier_members(connection_id, member, next_index, unused_gap) VALUES(?1, ?2, ?3, ?4) \
             ON CONFLICT(connection_id, member) DO UPDATE SET next_index = excluded.next_index, unused_gap = excluded.unused_gap \
             WHERE next_index IS NOT excluded.next_index OR unused_gap IS NOT excluded.unused_gap",
            params![
                connection,
                member.member,
                member.next_index,
                member.unused_gap
            ],
        )
    })?;
    Ok(header.saturating_add(members))
}

fn write_completion(
    transaction: &Transaction<'_>,
    connection_id: ConnectionId,
    completed_at: u64,
) -> Result<usize, StorageError> {
    let connection = connection_blob(connection_id);
    let changed = run(
        transaction,
        "marking scan complete",
        "UPDATE scan_frontier SET completed_at = ?2 WHERE connection_id = ?1 AND completed_at IS NOT ?2",
        params![
            connection,
            to_sql_u64(completed_at, "scan completion time")?
        ],
    )?;
    if changed == 0 {
        let framed: bool = transaction
            .prepare_cached("SELECT EXISTS(SELECT 1 FROM scan_frontier WHERE connection_id = ?1)")
            .and_then(|mut statement| statement.query_row(params![connection], |row| row.get(0)))
            .map_err(|error| map_sql_error("reading scan frontier", error))?;
        if !framed {
            return Err(StorageError::InvalidInput(
                "scan completion requires a scan frontier".to_owned(),
            ));
        }
    }
    Ok(changed)
}
