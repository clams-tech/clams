#![doc = r" Re-mapping a plugin connection's stored provider records under a new plugin mapping version, in one commit."]

use clams_journal::plugin::PluginOutcome;
use clams_ledger::ConnectionId;
use rusqlite::{Connection, OptionalExtension as _, Transaction, params};

use super::{
    chain_write::record_removals,
    checkpoint_transaction::CheckpointTransaction,
    plugin_checkpoint::store_outcome,
    plugin_read::{MAX_PLUGIN_PAGE_ROWS, StoredPluginRecord, record},
    plugin_trade_rows,
};
use crate::SqliteStorage;
use crate::api::StorageError;
use crate::codec::{connection_blob, map_sql_error};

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
    (provider_id, mapping_version): (&str, u32),
) -> Result<usize, StorageError> {
    transaction
        .prepare_cached(
            "UPDATE plugin_records SET mapping_version = ?3, \
             revision = (SELECT data_revision + 1 FROM root_state WHERE singleton = 1) \
             WHERE connection_id = ?1 AND provider_id = ?2",
        )
        .and_then(|mut statement| {
            statement.execute(params![connection, provider_id.as_bytes(), mapping_version])
        })
        .map_err(|error| map_sql_error("storing a plugin record's mapping version", error))
}

impl SqliteStorage {
    #[doc = "Re-maps every stored record of the plugin connection whose mapping version is not"]
    #[doc = "`mapping_version` through `remap`, and stores each result with that version in one commit:"]
    #[doc = "the record's accounting facts are replaced or removed. Records are read"]
    #[doc = "a bounded page at a time; the provider is never asked again. Returns how many records were"]
    #[doc = "re-mapped; with none outdated nothing is written."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns the first error of `remap`, a re-mapped activity that does not match its record, or a"]
    #[doc = "storage failure; any error leaves every table unchanged."]
    pub fn remap_plugin_records<E: From<StorageError>>(
        &mut self,
        connection_id: ConnectionId,
        mapping_version: u32,
        mut remap: impl FnMut(&StoredPluginRecord) -> Result<PluginOutcome, E>,
    ) -> Result<usize, E> {
        if !has_outdated(&self.connection, connection_id, mapping_version)? {
            return Ok(0);
        }
        let mut writer = CheckpointTransaction::begin(
            &mut self.connection,
            "re-mapping plugin records",
            connection_id,
        )?;
        let transaction = writer.transaction();
        let connection = connection_blob(connection_id);
        let (mut remapped, mut rows, mut removed) = (0_usize, 0_usize, 0_usize);
        let mut after = Vec::new();
        loop {
            let page = outdated_page(transaction, (connection_id, mapping_version), &after)?;
            let Some(last) = page.last() else {
                break;
            };
            after = last.provider_id.as_bytes().to_vec();
            let outcomes = page.iter().map(&mut remap).collect::<Result<Vec<_>, _>>()?;
            plugin_trade_rows::validate_assets(transaction, &outcomes)?;
            for (stored, outcome) in page.iter().zip(outcomes) {
                let id = stored.provider_id.as_str();
                outcome
                    .validate_identity(connection_id, id)
                    .map_err(|error| StorageError::InvalidInput(error.to_string()))?;
                let (changed, deleted) = store_outcome(transaction, connection_id, id, &outcome)?;
                rows = rows
                    .saturating_add(store_version(
                        transaction,
                        connection,
                        (id, mapping_version),
                    )?)
                    .saturating_add(changed);
                removed = removed.saturating_add(deleted);
                remapped = remapped.saturating_add(1);
            }
        }
        record_removals(transaction, connection, removed)?;
        writer.record_rows(rows.saturating_add(removed));
        writer.commit()?;
        Ok(remapped)
    }
}
