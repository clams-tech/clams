#![doc = r" Validation and write of Liquid chain facts and checkpoints."]

use crate::api::StorageError;
use bitcoin::hashes::Hash as _;
use clams_ledger::Revision;
use rusqlite::{Transaction, params};

use super::{
    chain_validation::{check_count, validate_connection_part},
    chain_write::{ConnectionFacts, each, run, write_connection_part},
    checkpoint_transaction::CheckpointTransaction,
    limits::check_bound,
    liquid_checkpoint::{
        LiquidCheckpoint, LiquidHeader, LiquidTransaction, MAX_LIQUID_HEADER_BYTES,
    },
};
use crate::SqliteStorage;

const MAX_LIQUID_TRANSACTION_BYTES: usize = 4_000_000;

fn facts(checkpoint: &LiquidCheckpoint) -> ConnectionFacts<'_> {
    ConnectionFacts {
        removed: &checkpoint.removed_transactions,
        attached: &checkpoint.connection_transactions,
        scripts: &checkpoint.watched_scripts,
        scripts_table: "liquid_watched_scripts",
        cursors: &checkpoint.cursors,
        frontier: checkpoint.frontier.as_ref(),
        completion: checkpoint.completion,
        full_pass: checkpoint.full_pass,
    }
}

fn validate_transaction(transaction: &LiquidTransaction) -> Result<(), StorageError> {
    if transaction.bytes.is_empty() {
        return Err(StorageError::InvalidInput(
            "Liquid transaction bytes must not be empty".to_owned(),
        ));
    }
    check_bound(
        "Liquid transaction bytes",
        MAX_LIQUID_TRANSACTION_BYTES,
        transaction.bytes.len(),
    )
}

fn validate_header(header: &LiquidHeader) -> Result<(), StorageError> {
    check_bound(
        "Liquid header bytes",
        MAX_LIQUID_HEADER_BYTES,
        header.header.as_ref().map_or(0, Vec::len),
    )
}

fn validate(checkpoint: &LiquidCheckpoint) -> Result<(), StorageError> {
    check_count("checkpoint transactions", checkpoint.transactions.len())?;
    check_count("checkpoint headers", checkpoint.headers.len())?;
    check_count("checkpoint opened outputs", checkpoint.opened_outputs.len())?;
    for output in &checkpoint.opened_outputs {
        check_bound(
            "Liquid output script bytes",
            super::chain_checkpoint::MAX_SCRIPT_BYTES,
            output.script.len(),
        )?;
    }
    checkpoint
        .transactions
        .iter()
        .try_for_each(validate_transaction)?;
    checkpoint.headers.iter().try_for_each(validate_header)?;
    validate_connection_part(&facts(checkpoint))
}

fn write_chain_facts(
    transaction: &Transaction<'_>,
    checkpoint: &LiquidCheckpoint,
) -> Result<usize, StorageError> {
    let transactions = each(&checkpoint.transactions, |item| {
        run(
            transaction,
            "storing Liquid transaction",
            "INSERT OR IGNORE INTO liquid_transactions(network, txid, tx) VALUES(?1, ?2, ?3)",
            params![checkpoint.network, item.txid.to_byte_array(), item.bytes],
        )
    })?;
    let headers = each(&checkpoint.headers, |item| {
        run(
            transaction,
            "storing Liquid header",
            "INSERT INTO liquid_headers(network, height, hash, time, header) VALUES(?1, ?2, ?3, ?4, ?5) \
             ON CONFLICT(network, height) DO UPDATE SET hash = excluded.hash, time = excluded.time, header = excluded.header \
             WHERE hash IS NOT excluded.hash OR time IS NOT excluded.time OR header IS NOT excluded.header",
            params![
                checkpoint.network,
                item.height,
                item.hash,
                item.time,
                item.header
            ],
        )
    })?;
    Ok(transactions.saturating_add(headers))
}

impl SqliteStorage {
    #[doc = "Commits one round of Liquid chain work atomically and returns the new root revision."]
    #[doc = ""]
    #[doc = "One `BEGIN IMMEDIATE`, one root revision bump, one bump of the connection's"]
    #[doc = "`data_revision`, one commit; when no row changed nothing is committed. Transactions already stored for the network are kept."]
    #[doc = "Connection facts share the Bitcoin archive tables. The same transaction stores `network` as"]
    #[doc = "the connection's Liquid genesis and registers `policy_asset` when no asset holds its reference"]
    #[doc = "or code."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects over-bound or malformed facts and unregistered connections before or during the"]
    #[doc = "write; any failure leaves every table unchanged. Content is never hashed or verified."]
    pub fn write_liquid_checkpoint(
        &mut self,
        checkpoint: &LiquidCheckpoint,
    ) -> Result<Revision, StorageError> {
        validate(checkpoint)?;
        let mut writer = CheckpointTransaction::begin(
            &mut self.connection,
            "writing Liquid checkpoint",
            checkpoint.connection_id,
        )?;
        let chain = write_chain_facts(writer.transaction(), checkpoint)?;
        let opened = super::liquid_outputs::write(
            writer.transaction(),
            &checkpoint.network,
            &checkpoint.opened_outputs,
        )?;
        let connection = write_connection_part(
            writer.transaction(),
            checkpoint.connection_id,
            &facts(checkpoint),
        )?;
        if opened != 0 {
            super::liquid_outputs::stamp_shared(writer.transaction(), checkpoint)?;
        }
        let removed = super::full_pass::remove_unreturned(
            writer.transaction(),
            crate::codec::connection_blob(checkpoint.connection_id),
            checkpoint.full_pass,
        )?;
        let network = super::source_network::write_network(
            writer.transaction(),
            checkpoint.connection_id,
            &checkpoint.network,
        )?;
        let asset = checkpoint
            .policy_asset
            .as_ref()
            .map_or(Ok(0), |definition| {
                crate::catalogue::register_policy_asset(writer.transaction(), definition)
            })?;
        writer.record_rows(
            [chain, connection, opened, removed, network, asset]
                .into_iter()
                .fold(0, usize::saturating_add),
        );
        writer.commit()
    }
}
