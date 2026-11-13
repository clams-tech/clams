#![doc = "Credential-free settings replacement shared by native node connections."]

use super::{
    NodeFailure,
    state::{NativeSettings, require_connection_kind},
};
use crate::connections::ConfigurationRejection;
use crate::connections::onchain_source::configured_source;
use crate::{Engine, connections::ConnectionStorageFailure};
use clams_ledger::Revision;
use clams_ledger::{ConnectionId, OnchainSourceId};
use clams_storage_sqlite::api::catalogue::{
    CatalogueChangeSet, CatalogueMutation, ConnectionConfiguration, ConnectionSettings,
    OnchainChain,
};

#[doc = r" One credential-free settings replacement for a registered node connection."]
pub(crate) struct NativeConfigure<'a, S, E: 'static> {
    pub(crate) native: &'a NativeSettings<S, E>,
    pub(crate) wrap: fn(S) -> ConnectionSettings,
    pub(crate) storage_failure: fn(ConnectionStorageFailure) -> E,
    pub(crate) connection_id: ConnectionId,
    pub(crate) configuration: &'a S,
    pub(crate) bitcoin_source: Option<OnchainSourceId>,
    pub(crate) invalid_configuration: fn(ConfigurationRejection) -> E,
}

impl Engine {
    #[doc = r" Validates and stores a node connection's settings after checking its kind, native"]
    #[doc = r" Bitcoin asset and source namespace ownership."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects invalid settings, a missing, inactive or wrong-kind connection, an unregistered"]
    #[doc = r" asset, an onchain source that is unregistered or serves another chain, a namespace"]
    #[doc = r" owned by another connection, or an atomic catalogue conflict."]
    pub(crate) fn configure_native<S, E>(
        &mut self,
        request: &NativeConfigure<'_, S, E>,
    ) -> Result<Revision, E>
    where
        S: Clone + Eq,
        E: NodeFailure,
    {
        let native = request.native;
        (native.validate)(request.configuration)?;
        let read = self.read()?;
        let descriptor = read
            .connection_descriptor(request.connection_id)?
            .ok_or_else(E::missing_connection)?;
        let (_, current) = require_connection_kind::<E>(descriptor, native.kind)?;
        crate::connections::bitcoin_asset::registered_native_bitcoin_asset(&read, E::from)?;
        if let Some(id) = request.bitcoin_source {
            configured_source(&read, id, OnchainChain::Bitcoin)
                .map_err(request.invalid_configuration)?;
        }
        if (native.owner)(&read, request.configuration)?
            .is_some_and(|owner| owner != request.connection_id)
        {
            return Err(E::source_scope_ownership_conflict());
        }
        drop(read);
        self.apply_catalogue(&CatalogueChangeSet {
            changes: vec![CatalogueMutation::PutConnectionConfiguration {
                configuration: ConnectionConfiguration {
                    connection_id: request.connection_id,
                    label: current.configuration.label,
                    config_reference: current.configuration.config_reference,
                    source_override: current.configuration.source_override,
                    settings: Some((request.wrap)(request.configuration.clone())),
                },
            }],
        })
        .map_err(|error| (request.storage_failure)(ConnectionStorageFailure::Failed(error)))
    }
}
