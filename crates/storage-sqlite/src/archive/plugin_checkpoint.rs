#![doc = r" The plugin connection checkpoint: one page of provider records, their activities, the connection's managed accounts and the plugin's cursor, written in one commit."]

use clams_journal::plugin::{PluginCheckpoint, PluginCheckpointError, PluginOutcome, PluginRecord};
use clams_ledger::{ConnectionId, Instrument, Revision};
use rusqlite::{Transaction, params};

use super::{
    chain_checkpoint::{MAX_CHECKPOINT_ITEMS, SourceCursor},
    chain_write::record_removals,
    checkpoint_transaction::CheckpointTransaction,
    cursor::upsert_cursor,
    full_pass::{FullPass, clear_cursors, remove_unreturned, restamp_through},
    limits::{check_bound, widen},
    managed_activity_rows::{delete_activity, replace_activity},
    plugin_charge_rows, plugin_trade_rows, plugin_transfer_rows,
};
use crate::SqliteStorage;
use crate::api::StorageError;
use crate::codec::{connection_blob, map_sql_error};

#[doc = "The `source_cursors` stream of a plugin connection's cursor."]
pub const PLUGIN_STREAM: &str = "plugin";
#[doc = "The `source_cursors` stream recording a plugin connection's last completed sync time in Unix seconds."]
pub const PLUGIN_SYNC_STREAM: &str = "plugin_sync";

fn cursor(checkpoint: &PluginCheckpoint) -> SourceCursor {
    SourceCursor {
        stream: PLUGIN_STREAM.to_owned(),
        cursor: checkpoint.cursor.clone(),
    }
}

fn checkpoint_error(error: &PluginCheckpointError) -> StorageError {
    if let PluginCheckpointError::LimitExceeded {
        resource,
        maximum,
        actual,
    } = error
    {
        StorageError::LimitExceeded {
            resource,
            maximum: widen(*maximum),
            actual: widen(*actual),
        }
    } else {
        StorageError::InvalidInput(error.to_string())
    }
}

fn invalid(message: String) -> StorageError {
    StorageError::InvalidInput(message)
}

fn require_plugin(
    transaction: &Transaction<'_>,
    connection: ConnectionId,
) -> Result<(), StorageError> {
    let plugin: bool = transaction
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM connections WHERE id = ?1 AND kind = 'plugin' AND state = 1)",
            params![connection_blob(connection)],
            |row| row.get(0),
        )
        .map_err(|error| map_sql_error("checking plugin connection", error))?;
    if plugin {
        Ok(())
    } else {
        Err(invalid(
            "a plugin checkpoint needs an active plugin connection".to_owned(),
        ))
    }
}

fn write_account(
    transaction: &Transaction<'_>,
    instrument: &Instrument,
    label: Option<&str>,
) -> Result<usize, StorageError> {
    transaction
        .prepare_cached(
            "INSERT INTO instruments(connection_id, kind, provider_key, label) VALUES(?1, ?2, ?3, ?4) \
             ON CONFLICT(connection_id, kind, provider_key) DO UPDATE SET label = excluded.label \
             WHERE label IS NOT excluded.label",
        )
        .and_then(|mut statement| {
            statement.execute(params![
                connection_blob(instrument.connection_id()),
                i64::from(instrument.kind().code()),
                instrument.provider_key(),
                label
            ])
        })
        .map_err(|error| map_sql_error("storing managed account", error))
}

#[doc = r" The next root data revision written onto rows changed by this transaction."]
pub(super) fn next_revision(transaction: &Transaction<'_>) -> Result<i64, StorageError> {
    transaction
        .query_row(
            "SELECT data_revision + 1 FROM root_state WHERE singleton = 1",
            [],
            |row| row.get(0),
        )
        .map_err(|error| map_sql_error("reading next data revision", error))
}

fn write_record(
    transaction: &Transaction<'_>,
    (connection, restamp, next_revision): ([u8; 16], i64, i64),
    record: &PluginRecord,
) -> Result<usize, StorageError> {
    transaction
        .prepare_cached(
            "INSERT INTO plugin_records(connection_id, provider_id, record, mapping_version, revision) \
             VALUES(?1, ?2, ?3, ?4, ?6) \
             ON CONFLICT(connection_id, provider_id) DO UPDATE SET record = excluded.record, \
             mapping_version = excluded.mapping_version, revision = excluded.revision \
             WHERE record IS NOT excluded.record OR mapping_version IS NOT excluded.mapping_version \
             OR revision <= ?5",
        )
        .and_then(|mut statement| {
            statement.execute(params![
                connection,
                record.provider_id.as_bytes(),
                crate::codec::encode_record_blob(
                    clams_source::RecordEncoding::OpaqueBytes,
                    &record.record,
                ),
                record.mapping_version,
                restamp,
                next_revision
            ])
        })
        .map_err(|error| map_sql_error("storing plugin record", error))
}

pub(super) fn delete_record(
    transaction: &Transaction<'_>,
    connection: [u8; 16],
    provider_id: &str,
) -> Result<usize, StorageError> {
    transaction
        .prepare_cached("DELETE FROM plugin_records WHERE connection_id = ?1 AND provider_id = ?2")
        .and_then(|mut statement| statement.execute(params![connection, provider_id.as_bytes()]))
        .map_err(|error| map_sql_error("deleting plugin record", error))
}

fn validate_deleted(checkpoint: &PluginCheckpoint, deleted: &[String]) -> Result<(), StorageError> {
    check_bound(
        "deleted plugin records",
        MAX_CHECKPOINT_ITEMS,
        deleted.len(),
    )?;
    let upserted: std::collections::BTreeSet<&str> = checkpoint
        .records
        .iter()
        .map(|record| record.provider_id.as_str())
        .collect();
    for id in deleted {
        if id.is_empty() || id.len() > clams_journal::transfer::managed_balance::MAX_SOURCE_ID_BYTES
        {
            return Err(invalid(format!(
                "deleted plugin record provider id must be 1 to {} bytes",
                clams_journal::transfer::managed_balance::MAX_SOURCE_ID_BYTES
            )));
        }
        if upserted.contains(id.as_str()) {
            return Err(invalid(format!(
                "plugin checkpoint both updates and deletes record {id}"
            )));
        }
    }
    Ok(())
}

#[doc = r" Replaces all accounting facts of one provider record with its latest outcome."]
#[doc = r""]
#[doc = r" Returns the rows the outcome changed and the earlier facts of another kind it removed."]
pub(super) fn store_outcome(
    transaction: &Transaction<'_>,
    connection: ConnectionId,
    provider_id: &str,
    outcome: &PluginOutcome,
    next_revision: i64,
) -> Result<(usize, usize), StorageError> {
    let clear_trade =
        || plugin_trade_rows::clear(transaction, connection, provider_id, next_revision);
    let clear_transfer =
        || plugin_transfer_rows::clear(transaction, connection, provider_id, next_revision);
    let delete = || delete_activity(transaction, connection, provider_id);
    match outcome {
        PluginOutcome::Activity(activity) => {
            plugin_charge_rows::delete_charges(transaction, connection, provider_id)?;
            Ok((
                replace_activity(transaction, activity)?,
                clear_trade()?.saturating_add(clear_transfer()?),
            ))
        }
        PluginOutcome::Trade(trade) => {
            let removed = clear_transfer()?.saturating_add(delete()?);
            Ok((
                plugin_trade_rows::replace(
                    transaction,
                    connection,
                    provider_id,
                    trade,
                    next_revision,
                )?,
                removed,
            ))
        }
        PluginOutcome::Transfer(transfer) => {
            let removed = clear_trade()?.saturating_add(delete()?);
            Ok((
                plugin_transfer_rows::replace(
                    transaction,
                    connection,
                    provider_id,
                    transfer,
                    next_revision,
                )?,
                removed,
            ))
        }
        PluginOutcome::ArchiveOnly => {
            plugin_charge_rows::delete_charges(transaction, connection, provider_id)?;
            Ok((
                0,
                delete()?
                    .saturating_add(clear_trade()?)
                    .saturating_add(clear_transfer()?),
            ))
        }
    }
}

fn upsert_completion(
    transaction: &Transaction<'_>,
    connection_id: ConnectionId,
    completed_at: Option<u64>,
) -> Result<usize, StorageError> {
    let Some(completed_at) = completed_at else {
        return Ok(0);
    };
    let marker = SourceCursor {
        stream: PLUGIN_SYNC_STREAM.to_owned(),
        cursor: completed_at.to_be_bytes().to_vec(),
    };
    upsert_cursor(transaction, connection_id, &marker)
}

impl SqliteStorage {
    #[doc = "Commits one page of plugin sync atomically: the managed accounts as instruments with their"]
    #[doc = "latest labels, each record overwritten with the provider's latest answer, each record's activity"]
    #[doc = "stored or removed, and the plugin's cursor under [`PLUGIN_STREAM`]."]
    #[doc = ""]
    #[doc = "`full_pass` names the full resync pass the page belongs to: its finishing page removes every"]
    #[doc = "record the pass did not return, with its activity, and a page that does not finish it keeps"]
    #[doc = "the stored cursor."]
    #[doc = ""]
    #[doc = "One `BEGIN IMMEDIATE`, one root revision bump, one bump of the connection's `data_revision`,"]
    #[doc = "one commit. When nothing changed no revision advances and nothing is committed."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects a checkpoint [`PluginCheckpoint::validate`] rejects, and a connection that is not an"]
    #[doc = "active plugin connection; any failure leaves every table unchanged."]
    pub fn write_plugin_checkpoint(
        &mut self,
        checkpoint: &PluginCheckpoint,
        deleted: &[String],
        full_pass: Option<FullPass>,
    ) -> Result<Revision, StorageError> {
        self.write_plugin_checkpoint_with_secret(checkpoint, deleted, full_pass, None, None)
    }

    #[doc = "Like [`Self::write_plugin_checkpoint`], and in the same transaction updates the stored"]
    #[doc = "`plugin_secret` when `updated_secret` is `Some` and records `completed_at` (Unix seconds)"]
    #[doc = "under [`PLUGIN_SYNC_STREAM`] when the sync finishes."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects invalid checkpoints, inactive or non-plugin connections, or storage errors without writing."]
    pub fn write_plugin_checkpoint_with_secret(
        &mut self,
        checkpoint: &PluginCheckpoint,
        deleted: &[String],
        full_pass: Option<FullPass>,
        updated_secret: Option<&[u8]>,
        completed_at: Option<u64>,
    ) -> Result<Revision, StorageError> {
        let instruments = checkpoint
            .validate()
            .map_err(|error| checkpoint_error(&error))?;
        validate_deleted(checkpoint, deleted)?;
        let cursor = cursor(checkpoint);
        let mut writer = CheckpointTransaction::begin(
            &mut self.connection,
            "writing plugin checkpoint",
            checkpoint.connection_id,
        )?;
        let transaction = writer.transaction();
        require_plugin(transaction, checkpoint.connection_id)?;
        plugin_trade_rows::validate_assets(
            transaction,
            checkpoint.records.iter().map(|record| &record.outcome),
        )?;
        let connection = connection_blob(checkpoint.connection_id);
        let restamp = restamp_through(full_pass)?;
        let next_revision = next_revision(transaction)?;
        let mut rows = 0_usize;
        for (instrument, account) in instruments.iter().zip(&checkpoint.accounts) {
            rows = rows.saturating_add(write_account(
                transaction,
                instrument,
                account.label.as_deref(),
            )?);
        }
        let mut removed = 0_usize;
        for record in &checkpoint.records {
            rows = rows.saturating_add(write_record(
                transaction,
                (connection, restamp, next_revision),
                record,
            )?);
            let (changed, outcome_deleted) = store_outcome(
                transaction,
                checkpoint.connection_id,
                &record.provider_id,
                &record.outcome,
                next_revision,
            )?;
            rows = rows.saturating_add(changed);
            removed = removed.saturating_add(outcome_deleted);
        }
        for id in deleted {
            removed = removed.saturating_add(delete_record(transaction, connection, id)?);
        }
        record_removals(transaction, connection, removed)?;
        rows = rows
            .saturating_add(removed)
            .saturating_add(remove_unreturned(transaction, connection, full_pass)?)
            .saturating_add(clear_cursors(transaction, connection, full_pass)?);
        let mut progress = if full_pass.is_none_or(|pass| pass.finish) {
            upsert_cursor(transaction, checkpoint.connection_id, &cursor)?
        } else {
            0
        };
        progress = progress.saturating_add(upsert_completion(
            transaction,
            checkpoint.connection_id,
            completed_at,
        )?);
        if let Some(secret) = updated_secret {
            let rotated = transaction
                .prepare_cached(
                    "INSERT INTO connection_material_secrets(connection_id, kind, value) \
                     SELECT ?1, ?2, ?3 WHERE EXISTS (SELECT 1 FROM connection_material WHERE connection_id = ?1) \
                     ON CONFLICT(connection_id, kind) DO UPDATE SET value = excluded.value \
                     WHERE value IS NOT excluded.value",
                )
                .and_then(|mut statement| {
                    statement.execute(params![
                        connection,
                        crate::connection_material::write::SECRET_PLUGIN_SECRET,
                        secret
                    ])
                })
                .map_err(|error| map_sql_error("updating rotated plugin credential", error))?;
            progress = progress.saturating_add(rotated);
        }
        writer.record_rows(rows);
        writer.record_progress_rows(progress);
        let revision = writer.commit()?;
        if updated_secret.is_some() {
            crate::private_file::restrict_database(&self.path).map_err(|error| {
                StorageError::backend(
                    "restricting rotated application credential database permissions",
                    error,
                )
            })?;
        }
        Ok(revision)
    }
}
