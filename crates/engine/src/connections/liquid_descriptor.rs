#![doc = r" Liquid descriptor configuration, managed viewing material and safe archive status."]

mod config;
pub(crate) use config::viewing_members;
mod types;

pub use types::{
    ConfigureLiquidDescriptorConnectionRequest, LiquidDescriptorConnectionError,
    LiquidDescriptorSyncStatus,
};

use crate::{Engine, EngineRead};
use clams_ledger::ConnectionId;
use clams_ledger::Revision;
use clams_storage_sqlite::api::catalogue::{ConnectionConfiguration, ConnectionSettings};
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
        let descriptor = self
            .read()?
            .connection_descriptor(request.connection_id)?
            .ok_or(LiquidDescriptorConnectionError::MissingConnection)?;
        let (connection, current) = require_liquid(descriptor)?;
        let input = serde_json::to_vec(&request.configuration)
            .map_err(LiquidDescriptorConnectionError::rejected)?;
        if input.len() > clams_storage_sqlite::api::catalogue::MAX_CONNECTION_SETTINGS_BYTES {
            return Err(LiquidDescriptorConnectionError::InvalidConfiguration);
        }
        let configuration = config::public_configuration(&request.configuration)?;
        let read = self.read()?;
        crate::connections::onchain_source::configured_source(
            &read,
            configuration.source_id,
            clams_storage_sqlite::api::catalogue::OnchainChain::Liquid,
        )?;
        drop(read);
        let viewing = serde_json::to_vec(
            &request
                .configuration
                .members
                .iter()
                .map(|member| member.descriptor.as_str())
                .collect::<Vec<_>>(),
        )
        .map_err(LiquidDescriptorConnectionError::rejected)?;
        let material = clams_storage_sqlite::ConnectionMaterial {
            binding: clams_storage_sqlite::ConnectionMaterialBinding {
                connection_id: request.connection_id,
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
        self.store
            .configure_connection_with_material(
                &ConnectionConfiguration {
                    connection_id: request.connection_id,
                    label: current.configuration.label,
                    config_reference: current.configuration.config_reference,
                    source_override: current.configuration.source_override,
                    settings: Some(ConnectionSettings::LiquidDescriptor(Box::new(
                        configuration,
                    ))),
                },
                &material,
            )
            .map_err(LiquidDescriptorConnectionError::from)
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
