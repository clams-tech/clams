#![doc = r" Creation of a connection identity and the root revision it advances."]

use super::{
    PreparedConnection, Revision, SqliteStorage, StorageError, begin_write, bump_revision,
    connection_blob, connection_state_code, map_sql_error, params, to_sql_u64,
};
use crate::api::catalogue::ConnectionConfigurationRecord;

impl SqliteStorage {
    #[doc = r" Creates a never-before-used active connection identity and returns the new root revision."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns validation or conflict errors for invalid or reused identities, and adapter errors if persistence fails."]
    pub fn create_connection(
        &mut self,
        prepared: &PreparedConnection,
    ) -> Result<Revision, StorageError> {
        prepared.validate()?;
        let transaction = begin_write(&mut self.connection, "creating connection")?;
        let exists =
            crate::catalogue::retained_connection_exists(&transaction, prepared.connection.id)
                .map_err(|error| map_sql_error("checking connection identity", error))?;
        if exists {
            return Err(StorageError::InvalidInput(format!(
                "connection {} already exists or was deleted; register a fresh connection identity",
                prepared.connection.id
            )));
        }
        transaction
            .execute(
                "INSERT INTO connections(id, kind, config_reference, generation, state) VALUES(?1, ?2, ?3, ?4, ?5)",
                params![
                    connection_blob(prepared.connection.id),
                    prepared.connection.kind.as_str(),
                    prepared.connection.config_reference,
                    to_sql_u64(prepared.connection.generation.0, "connection generation")?,
                    connection_state_code(prepared.connection.state)
                ],
            )
            .map_err(|error| map_sql_error("inserting connection", error))?;
        if let Some(configuration) = &prepared.configuration {
            crate::catalogue::claim_node_sources(&transaction, configuration)?;
            crate::catalogue::write_configuration(
                &transaction,
                &ConnectionConfigurationRecord {
                    configuration: configuration.clone(),
                    revision: Revision(1),
                },
            )?;
        }
        let revision = bump_revision(&transaction)?;
        transaction
            .commit()
            .map_err(|error| map_sql_error("committing connection creation", error))?;
        Ok(revision)
    }
}
