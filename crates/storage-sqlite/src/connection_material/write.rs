#![doc = "Atomic application-material replacement with live connection and source expectations."]

use std::collections::BTreeSet;

use clams_ledger::{ConnectionId, OnchainSourceId, Revision};

use rusqlite::{Transaction, TransactionBehavior, params};

use crate::{
    ConnectionMaterial, ConnectionMaterialBinding, SqliteStorage,
    api::{StorageError, catalogue::ConnectionSettings},
    codec::{connection_blob, map_sql_error},
};

impl SqliteStorage {
    #[doc = "Stores public connection settings and validated private material in one transaction."]
    #[doc = "The supplied material binding names the current configuration. The stored material is bound to the resulting configuration revision."]
    #[doc = "A changed wallet scope or viewing material reopens the stored scan so the next sync covers it again;"]
    #[doc = "a Liquid wallet that changes only its onchain source keeps its finished scan."]
    #[doc = "# Errors"]
    #[doc = "Rejects stale bindings and invalid settings without changing any record."]
    pub fn configure_connection_with_material(
        &mut self,
        configuration: &crate::api::catalogue::ConnectionConfiguration,
        material: &ConnectionMaterial,
    ) -> Result<Revision, StorageError> {
        if configuration.connection_id != material.binding.connection_id {
            return Err(StorageError::InvalidInput(
                "connection settings and viewing material name different connections".into(),
            ));
        }
        let changes = crate::api::catalogue::CatalogueChangeSet {
            changes: vec![
                crate::api::catalogue::CatalogueMutation::PutConnectionConfiguration {
                    configuration: configuration.clone(),
                },
            ],
        };
        changes.validate()?;
        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|error| map_sql_error("starting connection configuration", error))?;
        validate_replacements(&transaction, std::slice::from_ref(material))?;
        #[cfg(unix)]
        crate::private_file::restrict_database(&self.path).map_err(|error| {
            StorageError::backend(
                "restricting application credential database permissions",
                error,
            )
        })?;
        let previous = crate::catalogue::configuration(&transaction, configuration.connection_id)?;
        let viewing = super::read::read(&transaction, configuration.connection_id)?
            .and_then(|stored| stored.liquid_viewing);
        let reopen = viewing != material.liquid_viewing
            || scope_changed(
                previous
                    .as_ref()
                    .and_then(|record| record.configuration.settings.as_ref()),
                configuration.settings.as_ref(),
            );
        let revision = crate::catalogue::stage_catalogue(&transaction, &changes)?;
        let current = crate::catalogue::configuration(&transaction, configuration.connection_id)?
            .ok_or_else(|| {
            StorageError::MissingDependency("configured connection is unavailable".into())
        })?;
        let mut material = material.clone();
        material.binding.configuration_revision = current.revision;
        write(&transaction, &material)?;
        if reopen {
            transaction
                .execute(
                    "UPDATE scan_frontier SET coverage=1,completed_at=NULL WHERE connection_id=?1",
                    params![connection_blob(configuration.connection_id)],
                )
                .map_err(|error| map_sql_error("reopening configured wallet history", error))?;
        }
        transaction
            .commit()
            .map_err(|error| map_sql_error("committing connection configuration", error))?;
        Ok(revision)
    }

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

#[doc = "Whether `new` watches another wallet scope than `old`, so the stored scan must run again: a"]
#[doc = "Liquid wallet that changed only its onchain source keeps its scope."]
fn scope_changed(old: Option<&ConnectionSettings>, new: Option<&ConnectionSettings>) -> bool {
    let (
        Some(ConnectionSettings::LiquidDescriptor(old)),
        Some(ConnectionSettings::LiquidDescriptor(new)),
    ) = (old, new)
    else {
        return old != new;
    };
    let mut normalized = old.clone();
    normalized.source_id = new.source_id;
    normalized != *new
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

fn validate_shape(material: &ConnectionMaterial) -> Result<(), StorageError> {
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

fn validate_binding(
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

fn write(transaction: &Transaction<'_>, material: &ConnectionMaterial) -> Result<(), StorageError> {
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
