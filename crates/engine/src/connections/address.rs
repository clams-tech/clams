#![doc = r" Registered fixed-address configuration; syncing reads the chain archive."]

mod archive_plan;
mod chain_archive;
mod config;
mod types;

pub(in crate::connections) use archive_plan::archive_address;
pub use types::{AddressConnectionError, ConfigureAddressConnectionRequest};

use crate::connections::ConnectionStorageFailure;
use crate::connections::configuring::{ConfigurePlan, Configuring};
use crate::{Engine, connections::onchain_source::configured_source};
use clams_ledger::Revision;
use clams_storage_sqlite::api::catalogue::{
    CatalogueChangeSet, CatalogueMutation, ConnectionConfiguration, ConnectionSettings,
};
use config::{normalize, require_address};

impl Engine {
    #[doc = r" Canonicalizes and stores a finite fixed-address scope without network I/O."]
    #[doc = r" Existing display metadata and the local configuration reference are retained."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects missing, inactive or non-Address connections, invalid settings,"]
    #[doc = r" configuration conflicts and storage failures."]
    pub fn configure_address_connection(
        &mut self,
        request: &ConfigureAddressConnectionRequest,
    ) -> Result<Revision, AddressConnectionError> {
        let target = Configuring::Saved(request.connection_id);
        let plan = self.plan_address(target, &request.configuration)?;
        Ok(self
            .store_configuration(target, &plan)
            .map_err(ConnectionStorageFailure::Failed)?)
    }

    #[doc = r" Validates fixed-address settings for `target` without writing them."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the rejections of [`Self::configure_address_connection`], before any write."]
    pub(crate) fn plan_address(
        &self,
        target: Configuring<'_>,
        configuration: &clams_storage_sqlite::api::catalogue::AddressConnectionConfiguration,
    ) -> Result<ConfigurePlan, AddressConnectionError> {
        let connection_id = target.id();
        let read = self.read()?;
        let descriptor = target
            .descriptor(&read)?
            .ok_or(AddressConnectionError::MissingConnection)?;
        let (_, current) = require_address(descriptor)?;
        configured_source(
            &read,
            configuration.source_id,
            clams_storage_sqlite::api::catalogue::OnchainChain::Bitcoin,
        )?;
        let (configuration, _, watched) = normalize(configuration)?;
        super::bitcoin_asset::registered_native_bitcoin_asset(&read, AddressConnectionError::from)?;
        let settings = ConnectionSettings::BitcoinAddress(configuration);
        super::require_unclaimed::<AddressConnectionError>(
            &read,
            connection_id,
            &settings,
            &watched,
        )?;
        let mut updated = ConnectionConfiguration::new(
            connection_id,
            current.configuration.label,
            current.configuration.config_reference,
        )
        .with_settings(settings);
        if let Some(source_override) = current.configuration.source_override {
            updated = updated.with_source_override(source_override);
        }
        Ok(ConfigurePlan {
            changes: CatalogueChangeSet {
                changes: vec![CatalogueMutation::PutWatchedConnectionConfiguration {
                    configuration: updated,
                    watched,
                }],
            },
            material: None,
        })
    }
}

#[doc = "The indexed script keys of a configured Address connection before discovery."]
pub(crate) fn configured_address_scripts(
    settings: &clams_storage_sqlite::api::catalogue::AddressConnectionConfiguration,
) -> Result<Vec<clams_storage_sqlite::WatchedScript>, AddressConnectionError> {
    use clams_source::electrum::ScriptHash;
    let (_, scripts, _) = normalize(settings)?;
    scripts
        .into_iter()
        .enumerate()
        .map(|(index, entry)| {
            let script_hash = *ScriptHash::from_script(&entry.script).as_bytes();
            Ok(clams_storage_sqlite::WatchedScript {
                member: 0,
                index: u32::try_from(index).map_err(AddressConnectionError::rejected)?,
                script_hash,
                script: entry.script.into_bytes(),
                status: None,
            })
        })
        .collect()
}
