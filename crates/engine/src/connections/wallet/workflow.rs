#![doc = "Wallet connection workflows that store canonical settings without provider I/O."]

use super::{
    config::{NormalizedWallet, normalize_descriptors, normalize_xpub, require_wallet},
    types::{
        ConfigureDescriptorConnectionRequest, ConfigureXpubConnectionRequest, WalletConnectionError,
    },
};
use crate::Engine;
use crate::connections::ConnectionStorageFailure;
use crate::connections::configuring::{ConfigurePlan, Configuring};
use clams_ledger::Revision;
use clams_storage_sqlite::api::ConnectionKind;
use clams_storage_sqlite::api::catalogue::{
    BitcoinDescriptorConnectionConfiguration, BitcoinXpubConnectionConfiguration,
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
        let target = Configuring::Saved(request.connection_id);
        let plan = self.plan_xpub(target, &request.configuration)?;
        self.store_wallet(target, &plan)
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
        let target = Configuring::Saved(request.connection_id);
        let plan = self.plan_descriptor(target, &request.configuration)?;
        self.store_wallet(target, &plan)
    }

    #[doc = r" Validates `XPub` settings for `target` without writing them."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the rejections of [`Self::configure_xpub_connection`], before any write."]
    pub(crate) fn plan_xpub(
        &self,
        target: Configuring<'_>,
        configuration: &BitcoinXpubConnectionConfiguration,
    ) -> Result<ConfigurePlan, WalletConnectionError> {
        self.plan_wallet(target, ConnectionKind::XPub, normalize_xpub(configuration)?)
    }

    #[doc = r" Validates descriptor settings for `target` without writing them."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the rejections of [`Self::configure_descriptor_connection`], before any write."]
    pub(crate) fn plan_descriptor(
        &self,
        target: Configuring<'_>,
        configuration: &BitcoinDescriptorConnectionConfiguration,
    ) -> Result<ConfigurePlan, WalletConnectionError> {
        self.plan_wallet(
            target,
            ConnectionKind::Descriptor,
            normalize_descriptors(configuration)?,
        )
    }

    fn store_wallet(
        &mut self,
        target: Configuring<'_>,
        plan: &ConfigurePlan,
    ) -> Result<Revision, WalletConnectionError> {
        Ok(self
            .store_configuration(target, plan)
            .map_err(ConnectionStorageFailure::Failed)?)
    }

    fn plan_wallet(
        &self,
        target: Configuring<'_>,
        kind: ConnectionKind,
        normalized: NormalizedWallet,
    ) -> Result<ConfigurePlan, WalletConnectionError> {
        let connection_id = target.id();
        let read = self.read()?;
        let descriptor = target
            .descriptor(&read)?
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
        let mut configuration = ConnectionConfiguration::new(
            connection_id,
            current.configuration.label,
            connection.config_reference,
        )
        .with_settings(normalized.settings);
        if let Some(source_override) = current.configuration.source_override {
            configuration = configuration.with_source_override(source_override);
        }
        Ok(ConfigurePlan {
            changes: CatalogueChangeSet {
                changes: vec![CatalogueMutation::PutWatchedConnectionConfiguration {
                    configuration,
                    watched,
                }],
            },
            material: None,
        })
    }
}
