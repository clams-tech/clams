#![doc = r" Validation and write of Liquid chain facts and checkpoints."]

use crate::api::StorageError;
use bitcoin::hashes::Hash as _;
use clams_ledger::Revision;
use rusqlite::{Transaction, params};

use super::{
    HeaderSource,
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

#[doc = "Checks native Liquid input and checkpoint bounds before any durable write."]
pub(crate) fn validate_liquid_checkpoint(
    checkpoint: &LiquidCheckpoint,
) -> Result<(), StorageError> {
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
    source: HeaderSource,
) -> Result<usize, StorageError> {
    let transactions = each(&checkpoint.transactions, |item| {
        run(
            transaction,
            "storing Liquid transaction",
            "INSERT OR IGNORE INTO liquid_transactions(network, txid, tx) VALUES(?1, ?2, ?3)",
            params![checkpoint.network, item.txid.to_byte_array(), item.bytes],
        )
    })?;
    let headers = super::header_write::write(
        transaction,
        "liquid_headers",
        &checkpoint.network,
        checkpoint.connection_id,
        source,
        &checkpoint.connection_transactions,
        &checkpoint.headers,
    )?;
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
        validate_liquid_checkpoint(checkpoint)?;
        let mut writer = CheckpointTransaction::begin(
            &mut self.connection,
            "writing Liquid checkpoint",
            checkpoint.connection_id,
        )?;
        let rows = write_liquid_records(writer.transaction(), checkpoint, HeaderSource::Sync)?;
        writer.record_rows(rows);
        writer.commit()
    }
}

#[doc = "Writes the validated facts of a Liquid checkpoint within its caller's open transaction."]
pub(crate) fn write_liquid_records(
    transaction: &Transaction<'_>,
    checkpoint: &LiquidCheckpoint,
    source: HeaderSource,
) -> Result<usize, StorageError> {
    let opened =
        super::liquid_outputs::write(transaction, &checkpoint.network, &checkpoint.opened_outputs)?;
    let connection =
        write_connection_part(transaction, checkpoint.connection_id, &facts(checkpoint))?;
    let chain = write_chain_facts(transaction, checkpoint, source)?;
    if opened != 0 {
        super::liquid_outputs::stamp_shared(transaction, checkpoint)?;
    }
    let removed = super::full_pass::remove_unreturned(
        transaction,
        crate::codec::connection_blob(checkpoint.connection_id),
        checkpoint.full_pass,
    )?;
    let network = super::source_network::write_network(
        transaction,
        checkpoint.connection_id,
        &checkpoint.network,
    )?;
    let asset = checkpoint
        .policy_asset
        .as_ref()
        .map_or(Ok(0), |definition| {
            crate::catalogue::register_policy_asset(transaction, definition)
        })?;
    Ok([chain, connection, opened, removed, network, asset]
        .into_iter()
        .fold(0, usize::saturating_add))
}
