#![doc = "The connection a configure step targets and the one write that stores its plan."]

use clams_ledger::{ConnectionId, Revision};
use clams_storage_sqlite::{
    ConnectionMaterial,
    api::{
        PreparedConnection, StorageError,
        catalogue::{
            CatalogueChangeSet, CatalogueMutation, ConnectionConfigurationRecord,
            ConnectionSettings,
        },
    },
};

use crate::{Engine, EngineRead, connections::ConnectionDescriptor};

#[doc = "The connection a configure step targets: a saved one, or one created by the same write."]
#[derive(Clone, Copy)]
pub(crate) enum Configuring<'a> {
    #[doc = "A registered connection read from the committed root."]
    Saved(ConnectionId),
    #[doc = "A connection the write registers before it stores the configuration."]
    New(&'a PreparedConnection),
}

impl<'a> Configuring<'a> {
    #[doc = "The targeted connection's identity."]
    pub(crate) const fn id(self) -> ConnectionId {
        match self {
            Self::Saved(id) => id,
            Self::New(prepared) => prepared.connection.id,
        }
    }

    #[doc = "The targeted connection as the configure step sees it: the saved descriptor, or the"]
    #[doc = "registration as it will stand once inserted, at configuration revision 1."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns storage errors from reading a saved connection."]
    pub(crate) fn descriptor(
        self,
        read: &EngineRead<'_>,
    ) -> Result<Option<ConnectionDescriptor>, StorageError> {
        match self {
            Self::Saved(id) => read.connection_descriptor(id),
            Self::New(prepared) => Ok(Some(ConnectionDescriptor {
                connection: prepared.connection.clone(),
                configuration: prepared.configuration.clone().map(|configuration| {
                    ConnectionConfigurationRecord {
                        configuration,
                        revision: Revision(1),
                    }
                }),
            })),
        }
    }

    const fn registration(self) -> Option<&'a PreparedConnection> {
        match self {
            Self::Saved(_) => None,
            Self::New(prepared) => Some(prepared),
        }
    }
}

#[doc = "One validated configuration: its catalogue changes and the private material saved with them."]
pub(crate) struct ConfigurePlan {
    pub(crate) changes: CatalogueChangeSet,
    pub(crate) material: Option<ConnectionMaterial>,
}

impl ConfigurePlan {
    #[doc = "The settings this plan stores."]
    pub(crate) fn settings(&self) -> Option<&ConnectionSettings> {
        self.changes.changes.iter().find_map(|change| {
            if let CatalogueMutation::PutConnectionConfiguration { configuration }
            | CatalogueMutation::PutWatchedConnectionConfiguration { configuration, .. } = change
            {
                configuration.settings.as_ref()
            } else {
                None
            }
        })
    }
}

impl Engine {
    #[doc = "Stores `plan` for `target` in one transaction, registering a new target first."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns the storage rejection; nothing is written on error."]
    pub(crate) fn store_configuration(
        &mut self,
        target: Configuring<'_>,
        plan: &ConfigurePlan,
    ) -> Result<Revision, StorageError> {
        self.store.configure_connection(
            target.registration(),
            &plan.changes,
            plan.material.as_ref(),
        )
    }
}
