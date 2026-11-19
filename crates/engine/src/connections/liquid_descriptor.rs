#![doc = r" Liquid descriptor configuration, managed viewing material and safe archive status."]

mod config;
pub(crate) use config::viewing_members;
mod types;

pub use types::{
    ConfigureLiquidDescriptorConnectionRequest, LiquidDescriptorConnectionError,
    LiquidDescriptorSyncStatus,
};

use crate::connections::configuring::{ConfigurePlan, Configuring};
use crate::{Engine, EngineRead};
use clams_ledger::ConnectionId;
use clams_ledger::Revision;
use clams_storage_sqlite::api::catalogue::{
    CatalogueChangeSet, CatalogueMutation, ConnectionConfiguration, ConnectionSettings,
    LiquidDescriptorConnectionConfiguration,
};
use config::{archive_status, require_liquid};

impl Engine {
    #[doc = r" Stores public settings and watch-only confidential descriptors atomically without provider I/O."]
    #[doc = r""]
    #[doc = r" The network is learned at the first sync, which also registers the network's L-BTC."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects wrong lifecycle, invalid viewing descriptors, overlapping script ranges, or a"]
    #[doc = r" `source_id` that does not name a registered liquid-chain onchain source."]
    pub fn configure_liquid_descriptor_connection(
        &mut self,
        request: &ConfigureLiquidDescriptorConnectionRequest,
    ) -> Result<Revision, LiquidDescriptorConnectionError> {
        let target = Configuring::Saved(request.connection_id);
        let plan = self.plan_liquid_descriptor(target, &request.configuration)?;
        self.store_configuration(target, &plan)
            .map_err(LiquidDescriptorConnectionError::from)
    }

    #[doc = r" Validates Liquid descriptor settings for `target` without writing them."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the rejections of [`Self::configure_liquid_descriptor_connection`], before any"]
    #[doc = r" write."]
    pub(crate) fn plan_liquid_descriptor(
        &self,
        target: Configuring<'_>,
        supplied: &LiquidDescriptorConnectionConfiguration,
    ) -> Result<ConfigurePlan, LiquidDescriptorConnectionError> {
        let connection_id = target.id();
        let descriptor = target
            .descriptor(&self.read()?)?
            .ok_or(LiquidDescriptorConnectionError::MissingConnection)?;
        let (connection, current) = require_liquid(descriptor)?;
        let input =
            serde_json::to_vec(supplied).map_err(LiquidDescriptorConnectionError::rejected)?;
        if input.len() > clams_storage_sqlite::api::catalogue::MAX_CONNECTION_SETTINGS_BYTES {
            return Err(LiquidDescriptorConnectionError::InvalidConfiguration);
        }
        let configuration = config::public_configuration(supplied)?;
        let read = self.read()?;
        crate::connections::onchain_source::configured_source(
            &read,
            configuration.source_id,
            clams_storage_sqlite::api::catalogue::OnchainChain::Liquid,
        )?;
        drop(read);
        let viewing = serde_json::to_vec(
            &supplied
                .members
                .iter()
                .map(|member| member.descriptor.as_str())
                .collect::<Vec<_>>(),
        )
        .map_err(LiquidDescriptorConnectionError::rejected)?;
        let material = clams_storage_sqlite::ConnectionMaterial {
            binding: clams_storage_sqlite::ConnectionMaterialBinding {
                connection_id,
                generation: connection.generation,
                configuration_revision: current.revision,
                source: None,
            },
            rune: None,
            macaroon: None,
            lnc_pairing: None,
            client_secret: None,
            password: None,
            ca: None,
            rpc_cookie: None,
            liquid_viewing: Some(viewing),
            plugin_secret: None,
        };
        Ok(ConfigurePlan {
            changes: CatalogueChangeSet {
                changes: vec![CatalogueMutation::PutConnectionConfiguration {
                    configuration: ConnectionConfiguration {
                        connection_id,
                        label: current.configuration.label,
                        config_reference: current.configuration.config_reference,
                        source_override: current.configuration.source_override,
                        settings: Some(ConnectionSettings::LiquidDescriptor(Box::new(
                            configuration,
                        ))),
                    },
                }],
            },
            material: Some(material),
        })
    }
}

impl EngineRead<'_> {
    #[doc = r" Reads safe metadata: the connection's current archive revision as a run binding."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects wrong kind, lifecycle or missing settings."]
    pub fn liquid_descriptor_sync_status(
        &self,
        connection_id: ConnectionId,
    ) -> Result<Option<LiquidDescriptorSyncStatus>, LiquidDescriptorConnectionError> {
        archive_status(self, connection_id)
    }

    #[doc = r" Reads the genesis block hash the connection's source reported at its first sync."]
    #[doc = r""]
    #[doc = r" `None` means the connection has not synced, so it has no Liquid network yet."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Fails on storage errors or a malformed stored hash."]
    pub fn liquid_genesis(
        &self,
        connection_id: ConnectionId,
    ) -> Result<Option<elements::BlockHash>, clams_storage_sqlite::api::StorageError> {
        self.view().liquid_genesis(connection_id)
    }
}
