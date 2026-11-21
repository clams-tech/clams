#![doc = r" The plugin connection checkpoint: one page of provider records, their activities, the connection's managed accounts and the plugin's cursor, written in one commit."]

use clams_journal::plugin::{PluginCheckpoint, PluginCheckpointError, PluginOutcome, PluginRecord};
use clams_ledger::{ConnectionId, Instrument, Revision};
use rusqlite::{Transaction, params};

use super::{
    chain_checkpoint::SourceCursor,
    chain_write::record_removals,
    checkpoint_transaction::CheckpointTransaction,
    cursor::upsert_cursor,
    full_pass::{FullPass, clear_cursors, remove_unreturned, restamp_through},
    limits::widen,
    managed_activity_rows::{delete_activity, replace_activity},
    plugin_trade_rows,
};
use crate::SqliteStorage;
use crate::api::StorageError;
use crate::codec::{connection_blob, map_sql_error};

#[doc = "The `source_cursors` stream of a plugin connection's cursor."]
pub const PLUGIN_STREAM: &str = "plugin";

fn cursor(checkpoint: &PluginCheckpoint) -> SourceCursor {
    SourceCursor {
        stream: PLUGIN_STREAM.to_owned(),
        cursor: checkpoint.cursor.clone(),
    }
}

fn checkpoint_error(error: PluginCheckpointError) -> StorageError {
    match error {
        PluginCheckpointError::LimitExceeded {
            resource,
            maximum,
            actual,
        } => StorageError::LimitExceeded {
            resource,
            maximum: widen(maximum),
            actual: widen(actual),
        },
        invalid @ (PluginCheckpointError::ProviderId
        | PluginCheckpointError::ForeignActivity { .. }
        | PluginCheckpointError::InvalidTrade { .. }
        | PluginCheckpointError::DuplicateRecord { .. }
        | PluginCheckpointError::AccountLabel { .. }
        | PluginCheckpointError::Account(_)
        | PluginCheckpointError::DuplicateAccount) => {
            StorageError::InvalidInput(invalid.to_string())
        }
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

fn write_record(
    transaction: &Transaction<'_>,
    (connection, restamp): ([u8; 16], i64),
    record: &PluginRecord,
) -> Result<usize, StorageError> {
    transaction
        .prepare_cached(
            "INSERT INTO plugin_records(connection_id, provider_id, record, mapping_version, revision) \
             VALUES(?1, ?2, ?3, ?4, (SELECT data_revision + 1 FROM root_state WHERE singleton = 1)) \
             ON CONFLICT(connection_id, provider_id) DO UPDATE SET record = excluded.record, \
             mapping_version = excluded.mapping_version, revision = excluded.revision \
             WHERE record IS NOT excluded.record OR mapping_version IS NOT excluded.mapping_version \
             OR revision <= ?5",
        )
        .and_then(|mut statement| {
            statement.execute(params![
                connection,
                record.provider_id.as_bytes(),
                record.record,
                record.mapping_version,
                restamp
            ])
        })
        .map_err(|error| map_sql_error("storing plugin record", error))
}

#[doc = r" Replaces all accounting facts of one provider record with its latest outcome."]
pub(super) fn store_outcome(
    transaction: &Transaction<'_>,
    connection: ConnectionId,
    provider_id: &str,
    outcome: &PluginOutcome,
) -> Result<(usize, usize), StorageError> {
    match outcome {
        PluginOutcome::Activity(activity) => Ok((
            replace_activity(transaction, activity)?,
            plugin_trade_rows::clear(transaction, connection, provider_id)?,
        )),
        PluginOutcome::Trade(trade) => Ok((
            plugin_trade_rows::replace(transaction, connection, provider_id, trade)?,
            delete_activity(transaction, connection, provider_id)?,
        )),
        PluginOutcome::ArchiveOnly => Ok((
            0,
            delete_activity(transaction, connection, provider_id)?.saturating_add(
                plugin_trade_rows::clear(transaction, connection, provider_id)?,
            ),
        )),
    }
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
        full_pass: Option<FullPass>,
    ) -> Result<Revision, StorageError> {
        let instruments = checkpoint.validate().map_err(checkpoint_error)?;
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
            rows = rows.saturating_add(write_record(transaction, (connection, restamp), record)?);
            let (changed, deleted) = store_outcome(
                transaction,
                checkpoint.connection_id,
                &record.provider_id,
                &record.outcome,
            )?;
            rows = rows.saturating_add(changed);
            removed = removed.saturating_add(deleted);
        }
        record_removals(transaction, connection, removed)?;
        rows = rows
            .saturating_add(removed)
            .saturating_add(remove_unreturned(transaction, connection, full_pass)?)
            .saturating_add(clear_cursors(transaction, connection, full_pass)?);
        let progress = if full_pass.is_none_or(|pass| pass.finish) {
            upsert_cursor(transaction, checkpoint.connection_id, &cursor)?
        } else {
            0
        };
        writer.record_rows(rows);
        writer.record_progress_rows(progress);
        writer.commit()
    }
}
