#![doc = r" Bounds checks on a chain checkpoint before it is written."]

use crate::api::StorageError;

use super::chain_checkpoint::{
    BITCOIN_HEADER_BYTES, ChainCheckpoint, ChainHeader, ChainPrevout, ChainTransaction,
    MAX_CHECKPOINT_ITEMS, MAX_FRONTIER_MEMBERS, MAX_SCRIPT_BYTES, WatchedScript,
};
use super::chain_write::ConnectionFacts;
use super::cursor::validate_cursor;
use super::limits::check_bound;

#[doc = "Validates every bound of `checkpoint` before any statement runs. No content is hashed or verified."]
pub(super) fn validate(checkpoint: &ChainCheckpoint) -> Result<(), StorageError> {
    check_count("checkpoint transactions", checkpoint.transactions.len())?;
    check_count("checkpoint headers", checkpoint.headers.len())?;
    check_count("checkpoint prevouts", checkpoint.prevouts.len())?;
    checkpoint
        .transactions
        .iter()
        .try_for_each(validate_transaction)?;
    checkpoint.headers.iter().try_for_each(validate_header)?;
    checkpoint.prevouts.iter().try_for_each(validate_prevout)?;
    validate_connection_part(&ConnectionFacts {
        removed: &checkpoint.removed_transactions,
        attached: &checkpoint.connection_transactions,
        scripts: &checkpoint.watched_scripts,
        scripts_table: "watched_scripts",
        cursors: &checkpoint.cursors,
        frontier: checkpoint.frontier.as_ref(),
        completion: checkpoint.completion,
        full_pass: checkpoint.full_pass,
    })
}

#[doc = "Validates the connection-keyed facts shared by every archive kind."]
pub(super) fn validate_connection_part(facts: &ConnectionFacts<'_>) -> Result<(), StorageError> {
    check_count("checkpoint connection transactions", facts.attached.len())?;
    check_count("checkpoint removed transactions", facts.removed.len())?;
    check_count("checkpoint watched scripts", facts.scripts.len())?;
    check_count("checkpoint cursors", facts.cursors.len())?;
    facts.scripts.iter().try_for_each(validate_watched_script)?;
    facts.cursors.iter().try_for_each(validate_cursor)?;
    if let Some(frontier) = facts.frontier {
        check_bound(
            "frontier members",
            MAX_FRONTIER_MEMBERS,
            frontier.members.len(),
        )?;
    }
    Ok(())
}

pub(super) fn check_count(resource: &'static str, actual: usize) -> Result<(), StorageError> {
    check_bound(resource, MAX_CHECKPOINT_ITEMS, actual)
}

fn validate_transaction(transaction: &ChainTransaction) -> Result<(), StorageError> {
    if transaction.bytes.is_empty() {
        return Err(StorageError::InvalidInput(
            "chain transaction bytes must not be empty".to_owned(),
        ));
    }
    check_bound(
        "chain transaction bytes",
        clams_bitcoin::MAX_TRANSACTION_BYTES,
        transaction.bytes.len(),
    )
}

fn validate_header(header: &ChainHeader) -> Result<(), StorageError> {
    match &header.header {
        Some(bytes) if bytes.len() != BITCOIN_HEADER_BYTES => Err(StorageError::InvalidInput(
            "chain header must be 80 bytes".to_owned(),
        )),
        _ => Ok(()),
    }
}

fn validate_prevout(prevout: &ChainPrevout) -> Result<(), StorageError> {
    check_bound(
        "prevout script bytes",
        MAX_SCRIPT_BYTES,
        prevout.script.len(),
    )
}

fn validate_watched_script(script: &WatchedScript) -> Result<(), StorageError> {
    check_bound(
        "watched script bytes",
        MAX_SCRIPT_BYTES,
        script.script.len(),
    )?;
    check_bound(
        "script status bytes",
        MAX_SCRIPT_BYTES,
        script.status.as_ref().map_or(0, Vec::len),
    )
}
