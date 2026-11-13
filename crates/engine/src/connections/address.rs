#![doc = r" Registered fixed-address configuration; syncing reads the chain archive."]

mod archive_plan;
mod chain_archive;
mod config;
mod types;

pub(in crate::connections) use archive_plan::archive_address;
pub use types::{AddressConnectionError, ConfigureAddressConnectionRequest};

use crate::connections::ConnectionStorageFailure;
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
        let read = self.read()?;
        let descriptor = read
            .connection_descriptor(request.connection_id)?
            .ok_or(AddressConnectionError::MissingConnection)?;
        let (_, current) = require_address(descriptor)?;
        configured_source(
            &read,
            request.configuration.source_id,
            clams_storage_sqlite::api::catalogue::OnchainChain::Bitcoin,
        )?;
        let (configuration, _, watched) = normalize(&request.configuration)?;
        super::bitcoin_asset::registered_native_bitcoin_asset(&read, AddressConnectionError::from)?;
        let settings = ConnectionSettings::BitcoinAddress(configuration);
        super::require_unclaimed::<AddressConnectionError>(
            &read,
            request.connection_id,
            &settings,
            &watched,
        )?;
        drop(read);
        Ok(self
            .apply_catalogue(&CatalogueChangeSet {
                changes: vec![CatalogueMutation::PutWatchedConnectionConfiguration {
                    configuration: ConnectionConfiguration {
                        connection_id: request.connection_id,
                        label: current.configuration.label,
                        config_reference: current.configuration.config_reference,
                        source_override: current.configuration.source_override,
                        settings: Some(settings),
                    },
                    watched,
                }],
            })
            .map_err(ConnectionStorageFailure::Failed)?)
    }
}
