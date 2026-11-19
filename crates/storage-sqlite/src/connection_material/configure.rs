#![doc = "One-transaction connection configuration, optionally with registration and private material."]

use rusqlite::{TransactionBehavior, params};

use crate::{
    ConnectionMaterial, SqliteStorage,
    api::{
        PreparedConnection, StorageError,
        catalogue::{CatalogueChangeSet, CatalogueMutation, ConnectionSettings},
    },
    codec::{connection_blob, map_sql_error},
};

impl SqliteStorage {
    #[doc = "Applies one connection's configuration changes in one transaction, first creating the"]
    #[doc = "connection when `registration` is given and then saving `material` bound to the resulting"]
    #[doc = "configuration revision."]
    #[doc = ""]
    #[doc = "Without `material` the saved credentials follow the configuration change as"]
    #[doc = "`apply_catalogue` does. With it, the material replaces the saved set; for an existing"]
    #[doc = "connection its binding must name the current configuration. A changed wallet scope or"]
    #[doc = "viewing material reopens the stored scan so the next sync covers it again; a Liquid wallet"]
    #[doc = "that changes only its onchain source keeps its finished scan."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects an invalid or reused registration, invalid changes, material for another"]
    #[doc = "connection or a stale binding without changing any record."]
    pub fn configure_connection(
        &mut self,
        registration: Option<&PreparedConnection>,
        changes: &CatalogueChangeSet,
        material: Option<&ConnectionMaterial>,
    ) -> Result<clams_ledger::Revision, StorageError> {
        changes.validate()?;
        if let Some(material) = material
            && !configures(changes, material.binding.connection_id)
        {
            return Err(StorageError::InvalidInput(
                "connection settings and private material name different connections".into(),
            ));
        }
        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|error| map_sql_error("starting connection configuration", error))?;
        if let Some(prepared) = registration {
            crate::write::connection::insert(&transaction, prepared, None)?;
        }
        let Some(material) = material else {
            let revision = crate::catalogue::stage_catalogue(&transaction, changes)?;
            transaction
                .commit()
                .map_err(|error| map_sql_error("committing connection configuration", error))?;
            return Ok(revision);
        };
        super::write::validate_shape(material)?;
        if registration.is_none() {
            super::write::validate_binding(&transaction, &material.binding)?;
        }
        #[cfg(unix)]
        crate::private_file::restrict_database(&self.path).map_err(|error| {
            StorageError::backend(
                "restricting application credential database permissions",
                error,
            )
        })?;
        let id = material.binding.connection_id;
        let previous = crate::catalogue::configuration(&transaction, id)?;
        let viewing = super::read::read(&transaction, id)?.and_then(|stored| stored.liquid_viewing);
        let revision = crate::catalogue::stage_catalogue(&transaction, changes)?;
        let current = crate::catalogue::configuration(&transaction, id)?.ok_or_else(|| {
            StorageError::MissingDependency("configured connection is unavailable".into())
        })?;
        let reopen = viewing != material.liquid_viewing
            || scope_changed(
                previous
                    .as_ref()
                    .and_then(|record| record.configuration.settings.as_ref()),
                current.configuration.settings.as_ref(),
            );
        let mut material = material.clone();
        material.binding.configuration_revision = current.revision;
        super::write::write(&transaction, &material)?;
        if reopen {
            transaction
                .execute(
                    "UPDATE scan_frontier SET coverage=1,completed_at=NULL WHERE connection_id=?1",
                    params![connection_blob(id)],
                )
                .map_err(|error| map_sql_error("reopening configured wallet history", error))?;
        }
        transaction
            .commit()
            .map_err(|error| map_sql_error("committing connection configuration", error))?;
        Ok(revision)
    }
}

#[doc = "Whether `changes` configures `connection`."]
fn configures(changes: &CatalogueChangeSet, connection: clams_ledger::ConnectionId) -> bool {
    changes.changes.iter().any(|change| {
        if let CatalogueMutation::PutConnectionConfiguration { configuration }
        | CatalogueMutation::PutWatchedConnectionConfiguration { configuration, .. } = change
        {
            configuration.connection_id == connection
        } else {
            false
        }
    })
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
