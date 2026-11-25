#![doc = "Atomic application-material replacement with live connection and source expectations."]

use std::collections::BTreeSet;

use clams_ledger::{ConnectionId, OnchainSourceId, Revision};

use rusqlite::{Transaction, TransactionBehavior, params};

use crate::{
    ConnectionMaterial, ConnectionMaterialBinding, SqliteStorage,
    api::StorageError,
    codec::{connection_blob, map_sql_error},
};

impl SqliteStorage {
    #[doc = "Atomically replaces caller-validated private material for matching live bindings."]
    #[doc = "All connection, configuration and optional source revisions are checked in the write transaction."]
    #[doc = "Credential-only changes do not invalidate accounting generations or advance source cursors."]
    #[doc = "# Errors"]
    #[doc = "Rejects duplicate connections, inconsistent material or stale bindings without changing any row."]
    pub fn replace_connection_materials(
        &mut self,
        materials: &[ConnectionMaterial],
    ) -> Result<(), StorageError> {
        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|error| map_sql_error("starting application material replacement", error))?;
        validate_replacements(&transaction, materials)?;
        #[cfg(unix)]
        crate::private_file::restrict_database(&self.path).map_err(|error| {
            StorageError::backend(
                "restricting application credential database permissions",
                error,
            )
        })?;
        for material in materials {
            write(&transaction, material)?;
        }
        transaction
            .commit()
            .map_err(|error| map_sql_error("committing application material replacement", error))
    }
}

fn validate_replacements(
    transaction: &Transaction<'_>,
    materials: &[ConnectionMaterial],
) -> Result<(), StorageError> {
    let mut identities = BTreeSet::new();
    for material in materials {
        if !identities.insert(material.binding.connection_id) {
            return Err(StorageError::InvalidInput(
                "application material repeats a connection; supply one replacement per connection"
                    .into(),
            ));
        }
        validate_shape(material)?;
        validate_binding(transaction, &material.binding)?;
    }
    Ok(())
}

#[doc = "Saves `material` of the connection `transaction` has just registered, keeping the database file private."]
pub(crate) fn save_registered(
    transaction: &Transaction<'_>,
    database: &std::path::Path,
    material: &ConnectionMaterial,
) -> Result<(), StorageError> {
    validate_shape(material)?;
    #[cfg(unix)]
    crate::private_file::restrict_database(database).map_err(|error| {
        StorageError::backend(
            "restricting application credential database permissions",
            error,
        )
    })?;
    write(transaction, material)
}

pub(super) fn validate_shape(material: &ConnectionMaterial) -> Result<(), StorageError> {
    if material.macaroon.is_some() && material.lnc_pairing.is_some() {
        return Err(StorageError::InvalidInput(
            "application material must choose a macaroon or LNC pairing, not both".into(),
        ));
    }
    if material.rpc_cookie.is_some() && material.binding.source.is_none() {
        return Err(StorageError::InvalidInput(
            "application material RPC cookie requires its source binding".into(),
        ));
    }
    Ok(())
}

pub(super) fn validate_binding(
    transaction: &Transaction<'_>,
    binding: &ConnectionMaterialBinding,
) -> Result<(), StorageError> {
    let current: bool = transaction
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM connections c \
             JOIN catalogue_connection_configurations f ON f.id=c.id \
             WHERE c.id=?1 AND c.generation=?2 AND c.state=1 \
             AND f.revision=?3 AND f.deleted_at IS NULL)",
            params![
                connection_blob(binding.connection_id),
                binding.generation.0,
                binding.configuration_revision.0
            ],
            |row| row.get(0),
        )
        .map_err(|error| {
            map_sql_error("checking application material connection binding", error)
        })?;
    let source_current = if let Some((source, revision)) = binding.source {
        transaction
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM catalogue_onchain_sources \
                 WHERE id=?1 AND revision=?2 AND deleted_at IS NULL)",
                params![source.to_string(), revision.0],
                |row| row.get::<_, bool>(0),
            )
            .map_err(|error| map_sql_error("checking application material source binding", error))?
    } else {
        true
    };
    if !current || !source_current {
        return Err(StorageError::InvalidInput(
            "application material binding is stale; retry with the current connection configuration"
                .into(),
        ));
    }
    Ok(())
}

pub(super) fn write(
    transaction: &Transaction<'_>,
    material: &ConnectionMaterial,
) -> Result<(), StorageError> {
    let source_id = material
        .binding
        .source
        .map(|(id, _revision)| id.to_string());
    let source_revision = material.binding.source.map(|(_id, revision)| revision.0);
    transaction
        .execute(
            "INSERT INTO connection_material(connection_id,generation,configuration_revision,\
             source_id,source_revision,rune,macaroon,lnc_pairing,client_secret,password,ca,\
             rpc_cookie,liquid_viewing,plugin_secret) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14) \
             ON CONFLICT(connection_id) DO UPDATE SET generation=excluded.generation,\
             configuration_revision=excluded.configuration_revision,source_id=excluded.source_id,\
             source_revision=excluded.source_revision,rune=excluded.rune,macaroon=excluded.macaroon,\
             lnc_pairing=excluded.lnc_pairing,client_secret=excluded.client_secret,\
             password=excluded.password,ca=excluded.ca,rpc_cookie=excluded.rpc_cookie,\
             liquid_viewing=excluded.liquid_viewing,plugin_secret=excluded.plugin_secret",
            params![
                connection_blob(material.binding.connection_id),
                material.binding.generation.0,
                material.binding.configuration_revision.0,
                source_id,
                source_revision,
                material.rune,
                material.macaroon,
                material.lnc_pairing,
                material.client_secret,
                material.password,
                material.ca,
                material.rpc_cookie,
                material.liquid_viewing,
                material.plugin_secret
            ],
        )
        .map(drop)
        .map_err(|error| map_sql_error("writing application connection material", error))
}

pub(crate) fn configuration_changed(
    transaction: &Transaction<'_>,
    connection: ConnectionId,
    revision: Revision,
    preserve: bool,
) -> Result<(), StorageError> {
    let changed = if preserve {
        transaction.execute(
            "UPDATE connection_material SET configuration_revision=?2 WHERE connection_id=?1",
            params![connection_blob(connection), revision.0],
        )
    } else {
        transaction.execute(
            "DELETE FROM connection_material WHERE connection_id=?1",
            params![connection_blob(connection)],
        )
    };
    changed.map(drop).map_err(|error| {
        map_sql_error("updating application material configuration binding", error)
    })
}

pub(crate) fn source_changed(
    transaction: &Transaction<'_>,
    source: OnchainSourceId,
    revision: Option<Revision>,
) -> Result<(), StorageError> {
    let changed = if let Some(revision) = revision {
        transaction.execute(
            "UPDATE connection_material SET source_revision=?2 WHERE source_id=?1",
            params![source.to_string(), revision.0],
        )
    } else {
        transaction.execute(
            "UPDATE connection_material SET source_id=NULL,source_revision=NULL,rpc_cookie=NULL \
             WHERE source_id=?1",
            params![source.to_string()],
        )
    };
    changed
        .map(drop)
        .map_err(|error| map_sql_error("updating application material source binding", error))
}

pub(crate) fn clear_connection_rpc(
    transaction: &Transaction<'_>,
    connection: ConnectionId,
) -> Result<(), StorageError> {
    transaction
        .execute(
            "UPDATE connection_material SET source_id=NULL,source_revision=NULL,rpc_cookie=NULL \
             WHERE connection_id=?1",
            params![connection_blob(connection)],
        )
        .map(drop)
        .map_err(|error| map_sql_error("clearing application material RPC binding", error))
}
