#![doc = "Wallet connection workflows that store canonical settings without provider I/O."]

use super::{
    config::{NormalizedWallet, normalize_descriptors, normalize_xpub, require_wallet},
    types::{
        ConfigureDescriptorConnectionRequest, ConfigureXpubConnectionRequest, WalletConnectionError,
    },
};
use crate::Engine;
use crate::connections::ConnectionStorageFailure;
use clams_ledger::ConnectionId;
use clams_ledger::Revision;
use clams_storage_sqlite::api::ConnectionKind;
use clams_storage_sqlite::api::catalogue::{
    CatalogueChangeSet, CatalogueMutation, ConnectionConfiguration,
};

impl Engine {
    #[doc = r" Stores canonical public `XPub` settings without provider I/O."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns a safe wallet error for invalid settings or connection state."]
    pub fn configure_xpub_connection(
        &mut self,
        request: &ConfigureXpubConnectionRequest,
    ) -> Result<Revision, WalletConnectionError> {
        self.configure_wallet(
            request.connection_id,
            ConnectionKind::XPub,
            normalize_xpub(&request.configuration)?,
        )
    }

    #[doc = r" Stores validated public descriptor settings without provider I/O."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns a safe wallet error for invalid settings or connection state."]
    pub fn configure_descriptor_connection(
        &mut self,
        request: &ConfigureDescriptorConnectionRequest,
    ) -> Result<Revision, WalletConnectionError> {
        self.configure_wallet(
            request.connection_id,
            ConnectionKind::Descriptor,
            normalize_descriptors(&request.configuration)?,
        )
    }

    fn configure_wallet(
        &mut self,
        connection_id: ConnectionId,
        kind: ConnectionKind,
        normalized: NormalizedWallet,
    ) -> Result<Revision, WalletConnectionError> {
        let read = self.read()?;
        let descriptor = read
            .connection_descriptor(connection_id)?
            .ok_or(WalletConnectionError::MissingConnection)?;
        if descriptor.connection.kind != kind {
            return Err(WalletConnectionError::WrongConnectionKind);
        }
        let (connection, current) = require_wallet(descriptor)?;
        crate::connections::bitcoin_asset::registered_native_bitcoin_asset(
            &read,
            WalletConnectionError::from,
        )?;
        crate::connections::onchain_source::configured_source(
            &read,
            normalized.source_id,
            clams_storage_sqlite::api::catalogue::OnchainChain::Bitcoin,
        )?;
        let watched = crate::connections::watched_sources(
            normalized.members.iter().map(|member| &member.member),
        )?;
        crate::connections::require_unclaimed::<WalletConnectionError>(
            &read,
            connection_id,
            &normalized.settings,
            &watched,
        )?;
        let configuration = ConnectionConfiguration {
            connection_id,
            label: current.configuration.label,
            config_reference: connection.config_reference,
            source_override: current.configuration.source_override,
            settings: Some(normalized.settings),
        };
        drop(read);
        Ok(self
            .apply_catalogue(&CatalogueChangeSet {
                changes: vec![CatalogueMutation::PutWatchedConnectionConfiguration {
                    configuration,
                    watched,
                }],
            })
            .map_err(ConnectionStorageFailure::Failed)?)
    }
}
