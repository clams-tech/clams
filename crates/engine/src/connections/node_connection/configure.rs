#![doc = "Credential-free settings replacement shared by native node connections."]

use super::{
    NodeFailure, ReservedSourceOwner,
    state::{NativeSettings, require_connection_kind},
};
use crate::Engine;
use crate::connections::ConfigurationRejection;
use crate::connections::configuring::{ConfigurePlan, Configuring};
use crate::connections::onchain_source::configured_source;
use clams_ledger::OnchainSourceId;
use clams_storage_sqlite::api::catalogue::{
    CatalogueChangeSet, CatalogueMutation, ConnectionConfiguration, ConnectionSettings,
    OnchainChain,
};

#[doc = r" One credential-free settings replacement for a registered node connection."]
pub(crate) struct NativeConfigure<'a, S, E: 'static> {
    pub(crate) native: &'a NativeSettings<S, E>,
    pub(crate) wrap: fn(S) -> ConnectionSettings,
    pub(crate) target: Configuring<'a>,
    pub(crate) configuration: &'a S,
    pub(crate) bitcoin_source: OnchainSourceId,
    pub(crate) invalid_configuration: fn(ConfigurationRejection) -> E,
}

impl Engine {
    #[doc = r" Validates a node connection's settings after checking its kind, native"]
    #[doc = r" Bitcoin asset and source namespace ownership."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects invalid settings, a missing, inactive or wrong-kind connection, an unregistered"]
    #[doc = r" asset, an onchain source that is unregistered or serves another chain, a namespace"]
    #[doc = r" owned by another connection, or an atomic catalogue conflict."]
    pub(crate) fn plan_native<S, E>(
        &self,
        request: &NativeConfigure<'_, S, E>,
    ) -> Result<ConfigurePlan, E>
    where
        S: Clone + Eq,
        E: NodeFailure,
    {
        let native = request.native;
        (native.validate)(request.configuration)?;
        let read = self.read()?;
        let connection_id = request.target.id();
        let descriptor = request
            .target
            .descriptor(&read)?
            .ok_or_else(E::missing_connection)?;
        let (_, current) = require_connection_kind::<E>(descriptor, native.kind)?;
        crate::connections::bitcoin_asset::registered_native_bitcoin_asset(&read, E::from)?;
        configured_source(&read, request.bitcoin_source, OnchainChain::Bitcoin)
            .map_err(request.invalid_configuration)?;
        if let Some(owner) = (native.owner)(&read, request.configuration)?
            && owner != connection_id
        {
            return Err(E::source_scope_ownership_conflict(
                ReservedSourceOwner::lookup(&read, Some(owner))?,
            ));
        }
        let mut updated = ConnectionConfiguration::new(
            connection_id,
            current.configuration.label,
            current.configuration.config_reference,
        )
        .with_settings((request.wrap)(request.configuration.clone()));
        if let Some(source_override) = current.configuration.source_override {
            updated = updated.with_source_override(source_override);
        }
        Ok(ConfigurePlan {
            changes: CatalogueChangeSet {
                changes: vec![CatalogueMutation::PutConnectionConfiguration {
                    configuration: updated,
                }],
            },
            material: None,
        })
    }
}
