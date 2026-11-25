#![doc = "Configured wallet ownership and explicit hydration source selection."]

use super::{OnchainCsvError, OnchainCsvRequest};
use crate::EngineRead;
use crate::connections::{
    configured_address_scripts,
    onchain_source::{ResolvedOnchainSource, resolve_onchain_source},
};
use clams_storage_sqlite::WatchedScript;
use clams_storage_sqlite::api::{
    ConnectionKind, ConnectionState,
    catalogue::{ConnectionSettings, OnchainChain},
};

pub(super) const NEEDS_WALLET: &str = "use a configured Address, xpub or descriptor connection to supply Bitcoin wallet ownership for this transaction";

pub(super) const NEEDS_SYNC: &str =
    "sync the xpub or descriptor connection to establish which scripts it owns";

pub(super) struct Wallet {
    pub(super) review_reason: Option<&'static str>,
    pub(super) address_scripts: Vec<WatchedScript>,
    pub(super) source: Option<ResolvedOnchainSource>,
}

impl Wallet {
    pub(super) fn resolve(
        read: &EngineRead<'_>,
        request: &OnchainCsvRequest<'_>,
    ) -> Result<Self, OnchainCsvError> {
        let descriptor = read
            .connection_descriptor(request.connection_id)?
            .filter(|descriptor| descriptor.connection.state == ConnectionState::Active)
            .ok_or(OnchainCsvError::Invalid(
                "select an active Bitcoin wallet connection",
            ))?;
        if descriptor.connection.kind == ConnectionKind::Custom {
            if request.hydrate.is_some() {
                return Err(OnchainCsvError::Invalid(NEEDS_WALLET));
            }
            if read
                .engine()
                .store
                .custom_import_network(request.connection_id)?
                .is_some_and(|network| network != request.network)
            {
                return Err(OnchainCsvError::Invalid(
                    "onchain CSV network differs from this connection's existing imports",
                ));
            }
            return Ok(Self {
                review_reason: Some(NEEDS_WALLET),
                address_scripts: Vec::new(),
                source: None,
            });
        }
        let settings = descriptor
            .configuration
            .and_then(|record| record.configuration.settings)
            .ok_or(OnchainCsvError::Invalid(
                "configure the Bitcoin wallet connection before import",
            ))?;
        let (network, source_id, address_scripts) = match settings {
            ConnectionSettings::BitcoinAddress(settings) => (
                settings.network,
                settings.source_id,
                configured_address_scripts(&settings).map_err(OnchainCsvError::hydrate)?,
            ),
            ConnectionSettings::BitcoinDescriptor(settings) => {
                (settings.network, settings.source_id, Vec::new())
            }
            ConnectionSettings::BitcoinXpub(settings) => {
                (settings.network, settings.source_id, Vec::new())
            }
            ConnectionSettings::Nwc(_)
            | ConnectionSettings::CoreLn(_)
            | ConnectionSettings::Lnd(_)
            | ConnectionSettings::Phoenixd(_)
            | ConnectionSettings::LiquidDescriptor(_)
            | ConnectionSettings::Plugin(_) => {
                return Err(OnchainCsvError::Invalid(
                    "select an Address, xpub or descriptor connection for onchain CSV",
                ));
            }
        };
        if network != request.network {
            return Err(OnchainCsvError::Invalid(
                "onchain CSV network differs from the configured Bitcoin wallet",
            ));
        }
        let source = if let Some(explicit) = request.hydrate {
            if explicit != source_id {
                return Err(OnchainCsvError::Invalid(
                    "select the Bitcoin source configured for this wallet when hydrating",
                ));
            }
            let source = resolve_onchain_source(read, explicit)?;
            if source.chain != OnchainChain::Bitcoin {
                return Err(OnchainCsvError::Invalid(
                    "onchain CSV hydration requires a Bitcoin source",
                ));
            }
            Some(source)
        } else {
            None
        };
        Ok(Self {
            review_reason: (address_scripts.is_empty()
                && read
                    .engine()
                    .store
                    .watched_scripts_page(request.connection_id, None, 1)?
                    .is_empty())
            .then_some(NEEDS_SYNC),
            address_scripts,
            source,
        })
    }
}
