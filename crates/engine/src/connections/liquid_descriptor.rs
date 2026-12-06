#![doc = r" Liquid descriptor configuration, managed viewing material and safe archive status."]

mod config;
pub(crate) use config::viewing_members;
mod types;

pub use types::{
    ConfigureLiquidDescriptorConnectionRequest, LiquidDescriptorConnectionError,
    LiquidDescriptorSyncStatus,
};

#[doc = "Summary of one supplied confidential SLIP-77 Liquid descriptor (single-path or multipath)."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LiquidDescriptorShape {
    #[doc = "Number of expanded single-path branches (`1` for single-path, `2` for `<0;1>`)."]
    pub branches: usize,
    #[doc = "Whether the descriptor contains an unhardened wildcard range."]
    pub ranged: bool,
}

#[doc = "Parses a confidential SLIP-77 Liquid descriptor (single-path or multipath) and reports its branch count and wildcard shape."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Returns a sanitized descriptor error if the descriptor is malformed or unsupported."]
pub fn inspect_liquid_descriptor(
    descriptor: &str,
) -> Result<LiquidDescriptorShape, LiquidDescriptorConnectionError> {
    let branches = clams_liquid_wallet::Slip77Descriptor::parse_all(descriptor)?;
    Ok(LiquidDescriptorShape {
        branches: branches.len(),
        ranged: branches
            .iter()
            .any(clams_liquid_wallet::Slip77Descriptor::is_ranged),
    })
}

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
        let mut updated = ConnectionConfiguration::new(
            connection_id,
            current.configuration.label,
            current.configuration.config_reference,
        )
        .with_settings(ConnectionSettings::LiquidDescriptor(Box::new(
            configuration,
        )));
        if let Some(source_override) = current.configuration.source_override {
            updated = updated.with_source_override(source_override);
        }
        Ok(ConfigurePlan {
            changes: CatalogueChangeSet {
                changes: vec![CatalogueMutation::PutConnectionConfiguration {
                    configuration: updated,
                }],
            },
            material: Some(material),
        })
    }

    #[doc = "Validates updating a Liquid connection's `policy_asset` without modifying stored viewing material."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns wrong kind, inactive lifecycle, missing settings, or storage errors."]
    pub fn preview_liquid_policy_asset(
        &mut self,
        connection_id: ConnectionId,
        policy_asset: Option<elements::AssetId>,
    ) -> Result<Revision, LiquidDescriptorConnectionError> {
        let plan = self.plan_liquid_policy_asset(connection_id, policy_asset)?;
        Ok(self.preview_catalogue(&plan.changes)?)
    }

    #[doc = "Updates a Liquid connection's `policy_asset` in place while preserving its stored viewing material."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns wrong kind, inactive lifecycle, missing settings, or storage errors."]
    pub fn update_liquid_policy_asset(
        &mut self,
        connection_id: ConnectionId,
        policy_asset: Option<elements::AssetId>,
    ) -> Result<Revision, LiquidDescriptorConnectionError> {
        let plan = self.plan_liquid_policy_asset(connection_id, policy_asset)?;
        self.store_configuration(Configuring::Saved(connection_id), &plan)
            .map_err(LiquidDescriptorConnectionError::from)
    }

    fn plan_liquid_policy_asset(
        &self,
        connection_id: ConnectionId,
        policy_asset: Option<elements::AssetId>,
    ) -> Result<ConfigurePlan, LiquidDescriptorConnectionError> {
        let descriptor = self
            .read()?
            .connection_descriptor(connection_id)?
            .ok_or(LiquidDescriptorConnectionError::MissingConnection)?;
        let (_connection, current) = require_liquid(descriptor)?;
        let mut settings = config::settings(&current)?.clone();
        settings.policy_asset = policy_asset;
        settings
            .check()
            .map_err(crate::connections::ConfigurationRejection::new)?;
        let mut updated = ConnectionConfiguration::new(
            connection_id,
            current.configuration.label,
            current.configuration.config_reference,
        )
        .with_settings(ConnectionSettings::LiquidDescriptor(Box::new(settings)));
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
