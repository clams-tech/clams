#![doc = r" Re-mapping a plugin connection's stored provider records under a new plugin mapping version, one bounded page transaction at a time without holding a write lock during plugin execution."]

use clams_journal::plugin::PluginOutcome;
use clams_ledger::ConnectionId;
use rusqlite::{Connection, OptionalExtension as _, Transaction, params};

use super::{
    chain_write::record_removals,
    checkpoint_transaction::CheckpointTransaction,
    plugin_checkpoint::{delete_record, next_revision, store_outcome},
    plugin_read::{MAX_PLUGIN_PAGE_ROWS, StoredPluginRecord, record},
    plugin_trade_rows,
};
use crate::SqliteStorage;
use crate::api::StorageError;
use crate::codec::{connection_blob, map_sql_error};

#[doc = "Result of re-mapping one stored plugin record."]
#[non_exhaustive]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RemapAction {
    #[doc = "Overwrite derived accounting facts with this new outcome at the new mapping version."]
    Outcome(Box<PluginOutcome>),
    #[doc = "Delete the stored provider record and cascade-remove all of its derived facts."]
    Delete,
}

const OUTDATED: &str = "SELECT provider_id, record, mapping_version FROM plugin_records \
     WHERE connection_id = ?1 AND mapping_version <> ?2 AND provider_id > ?3 ORDER BY provider_id LIMIT ?4";

fn outdated_page(
    connection: &Connection,
    (connection_id, mapping_version): (ConnectionId, u32),
    after: &[u8],
) -> Result<Vec<StoredPluginRecord>, StorageError> {
    let read_error = |error| map_sql_error("reading plugin records to re-map", error);
    let mut statement = connection.prepare_cached(OUTDATED).map_err(read_error)?;
    let mut rows = statement
        .query(params![
            connection_blob(connection_id),
            mapping_version,
            after,
            i64::try_from(MAX_PLUGIN_PAGE_ROWS).map_err(StorageError::invalid_because(
                "the plugin page bound is not representable",
            ))?
        ])
        .map_err(read_error)?;
    let mut page = Vec::new();
    while let Some(row) = rows.next().map_err(read_error)? {
        page.push(record(row)?);
    }
    Ok(page)
}

fn has_outdated(
    connection: &Connection,
    connection_id: ConnectionId,
    mapping_version: u32,
) -> Result<bool, StorageError> {
    connection
        .query_row(
            "SELECT 1 FROM plugin_records WHERE connection_id = ?1 AND mapping_version <> ?2 LIMIT 1",
            params![connection_blob(connection_id), mapping_version],
            |row| row.get::<_, i64>(0),
        )
        .optional()
        .map(|found| found.is_some())
        .map_err(|error| map_sql_error("checking plugin record mapping versions", error))
}

fn store_version(
    transaction: &Transaction<'_>,
    connection: [u8; 16],
    (provider_id, mapping_version, revision): (&str, u32, i64),
) -> Result<usize, StorageError> {
    transaction
        .prepare_cached(
            "UPDATE plugin_records SET mapping_version = ?3, revision = ?4 \
             WHERE connection_id = ?1 AND provider_id = ?2",
        )
        .and_then(|mut statement| {
            statement.execute(params![
                connection,
                provider_id.as_bytes(),
                mapping_version,
                revision
            ])
        })
        .map_err(|error| map_sql_error("storing a plugin record's mapping version", error))
}

fn commit_page(
    connection: &mut Connection,
    connection_id: ConnectionId,
    mapping_version: u32,
    page: &[StoredPluginRecord],
    actions: Vec<RemapAction>,
) -> Result<usize, StorageError> {
    if actions.len() != page.len() {
        return Err(StorageError::InvalidInput(
            "remap returned a different number of outcomes than records".to_owned(),
        ));
    }
    let mut writer =
        CheckpointTransaction::begin(connection, "re-mapping plugin records", connection_id)?;
    let transaction = writer.transaction();
    let revision = next_revision(transaction)?;
    let blob = connection_blob(connection_id);
    plugin_trade_rows::validate_assets(
        transaction,
        actions.iter().filter_map(|action| match action {
            RemapAction::Outcome(outcome) => Some(outcome.as_ref()),
            RemapAction::Delete => None,
        }),
    )?;
    let (mut rows, mut removed) = (0_usize, 0_usize);
    for (stored, action) in page.iter().zip(actions) {
        let id = stored.provider_id.as_str();
        match action {
            RemapAction::Outcome(outcome) => {
                outcome
                    .validate_identity(connection_id, id)
                    .map_err(|error| StorageError::InvalidInput(error.to_string()))?;
                let (changed, deleted) =
                    store_outcome(transaction, connection_id, id, &outcome, revision)?;
                rows = rows
                    .saturating_add(store_version(
                        transaction,
                        blob,
                        (id, mapping_version, revision),
                    )?)
                    .saturating_add(changed);
                removed = removed.saturating_add(deleted);
            }
            RemapAction::Delete => {
                removed = removed.saturating_add(delete_record(transaction, blob, id)?);
            }
        }
    }
    record_removals(transaction, blob, removed)?;
    writer.record_rows(rows.saturating_add(removed));
    writer.commit()?;
    Ok(page.len())
}

impl SqliteStorage {
    #[doc = "Re-maps every stored record of the plugin connection whose mapping version is not"]
    #[doc = "`mapping_version` through `remap_page`, committing one bounded page per transaction"]
    #[doc = "so Wasm execution never holds the write lock and large archives resume cleanly."]
    #[doc = "Returns how many records were re-mapped; with none outdated nothing is written."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns the first error of `remap_page`, a re-mapped outcome that does not match its"]
    #[doc = "record, or a storage failure; the failing page leaves every table unchanged."]
    pub fn remap_plugin_records<E: From<StorageError>>(
        &mut self,
        connection_id: ConnectionId,
        mapping_version: u32,
        mut remap_page: impl FnMut(&[StoredPluginRecord]) -> Result<Vec<RemapAction>, E>,
    ) -> Result<usize, E> {
        if !has_outdated(&self.connection, connection_id, mapping_version)? {
            return Ok(0);
        }
        let mut remapped = 0_usize;
        let mut after = Vec::new();
        loop {
            let page = outdated_page(&self.connection, (connection_id, mapping_version), &after)?;
            let Some(last) = page.last() else {
                break;
            };
            after = last.provider_id.as_bytes().to_vec();
            let actions = remap_page(&page)?;
            let committed = commit_page(
                &mut self.connection,
                connection_id,
                mapping_version,
                &page,
                actions,
            )?;
            remapped = remapped.saturating_add(committed);
        }
        Ok(remapped)
    }
}
