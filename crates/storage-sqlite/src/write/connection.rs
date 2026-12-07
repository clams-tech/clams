#![doc = r" Creation of a connection identity and the root revision it advances."]

use super::{
    PreparedConnection, Revision, SqliteStorage, StorageError, begin_write, bump_revision,
    connection_blob, connection_state_code, map_sql_error, params, to_sql_u64,
};
use crate::ConnectionMaterial;
use crate::api::ConnectionKind;
use crate::api::catalogue::ConnectionConfigurationRecord;
use clams_journal::plugin::PluginId;

impl SqliteStorage {
    #[doc = r" Creates a never-before-used active connection identity and returns the new root revision."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns validation or conflict errors for invalid or reused identities or a plugin kind,"]
    #[doc = r" and adapter errors if persistence fails."]
    pub fn create_connection(
        &mut self,
        prepared: &PreparedConnection,
    ) -> Result<Revision, StorageError> {
        self.insert_connection(prepared, None, None)
    }

    #[doc = r" Creates a never-before-used active plugin connection that syncs through `plugin`, saving"]
    #[doc = r" `material` (its CA, bound to configuration revision 1) in the same commit, and returns the"]
    #[doc = r" new root revision."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the errors of `create_connection`, invalid input when the kind is not plugin, and"]
    #[doc = r" invalid material or material for another connection."]
    pub fn create_plugin_connection(
        &mut self,
        prepared: &PreparedConnection,
        plugin: &PluginId,
        material: Option<&ConnectionMaterial>,
    ) -> Result<Revision, StorageError> {
        if material.is_some_and(|material| material.binding.connection_id != prepared.connection.id)
        {
            return Err(StorageError::InvalidInput(
                "connection settings and private material name different connections".into(),
            ));
        }
        self.insert_connection(prepared, Some(plugin), material)
    }

    fn insert_connection(
        &mut self,
        prepared: &PreparedConnection,
        plugin: Option<&PluginId>,
        material: Option<&ConnectionMaterial>,
    ) -> Result<Revision, StorageError> {
        let transaction = begin_write(&mut self.connection, "creating connection")?;
        insert(&transaction, prepared, plugin)?;
        if let Some(material) = material {
            crate::connection_material::save_registered(&transaction, material)?;
        }
        let revision = bump_revision(&transaction)?;
        transaction
            .commit()
            .map_err(|error| map_sql_error("committing connection creation", error))?;
        if material.is_some() {
            crate::private_file::restrict_database(&self.path).map_err(|error| {
                StorageError::backend(
                    "restricting application credential database permissions",
                    error,
                )
            })?;
        }
        Ok(revision)
    }

    #[doc = r" Persists or clears the sanitized error message and UTC epoch seconds of the last failed sync."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns adapter errors if the update cannot be committed."]
    pub fn set_connection_last_sync_error(
        &mut self,
        connection_id: clams_ledger::ConnectionId,
        error: Option<(&str, i64)>,
    ) -> Result<(), StorageError> {
        let transaction = begin_write(&mut self.connection, "updating connection sync error")?;
        let (message, at) = match error {
            Some((text, secs)) => {
                let bounded: String = text.chars().take(500).collect();
                let non_empty = if bounded.is_empty() {
                    "connection sync failed".to_owned()
                } else {
                    bounded
                };
                (Some(non_empty), Some(secs.max(0)))
            }
            None => (None, None),
        };
        transaction
            .execute(
                "UPDATE connections SET last_sync_error = ?2, last_sync_error_at = ?3 WHERE id = ?1",
                params![connection_blob(connection_id), message, at],
            )
            .map_err(|err| map_sql_error("updating connection last sync error", err))?;
        transaction
            .commit()
            .map_err(|err| map_sql_error("committing connection last sync error", err))
    }
}

#[doc = r" Validates `prepared` and inserts it with its initial configuration inside `transaction`,"]
#[doc = r" without advancing the root revision."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns validation or conflict errors for an invalid or reused identity, or a plugin kind"]
#[doc = r" without its plugin, and adapter errors if persistence fails."]
pub(crate) fn insert(
    transaction: &rusqlite::Transaction<'_>,
    prepared: &PreparedConnection,
    plugin: Option<&PluginId>,
) -> Result<(), StorageError> {
    prepared.validate()?;
    match (prepared.connection.kind == ConnectionKind::Plugin, plugin) {
        (true, None) => {
            return Err(StorageError::InvalidInput(
                "a plugin connection must name its plugin; add it with connection add plugin --plugin ID"
                    .to_owned(),
            ));
        }
        (false, Some(_)) => {
            return Err(StorageError::InvalidInput(
                "only a plugin connection names a plugin".to_owned(),
            ));
        }
        (true, Some(_)) | (false, None) => {}
    }
    let exists = crate::catalogue::retained_connection_exists(transaction, prepared.connection.id)
        .map_err(|error| map_sql_error("checking connection identity", error))?;
    if exists {
        return Err(StorageError::InvalidInput(format!(
            "connection {} already exists or was deleted; register a fresh connection identity",
            prepared.connection.id
        )));
    }
    transaction
        .execute(
            "INSERT INTO connections(id, kind, config_reference, generation, state, plugin_id) VALUES(?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                connection_blob(prepared.connection.id),
                prepared.connection.kind.as_str(),
                prepared.connection.config_reference,
                to_sql_u64(prepared.connection.generation.0, "connection generation")?,
                connection_state_code(prepared.connection.state),
                plugin.map(PluginId::as_str)
            ],
        )
        .map_err(|error| map_sql_error("inserting connection", error))?;
    if let Some(configuration) = &prepared.configuration {
        crate::catalogue::claim_node_sources(transaction, configuration)?;
        crate::catalogue::write_configuration(
            transaction,
            &ConnectionConfigurationRecord {
                configuration: configuration.clone(),
                revision: Revision(1),
            },
        )?;
    }
    Ok(())
}
