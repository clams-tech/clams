#![doc = "Address connection settings validation and the scripts they watch."]

use super::AddressConnectionError;
use crate::connections::ConfigurationRejection;
use crate::connections::ConnectionDescriptor;
use clams_bitcoin_wallet::definition::{DefinitionLimits, DerivationRange, WalletDefinition};
use clams_storage_sqlite::api::catalogue::{
    AddressConnectionConfiguration, ConfigurationReason, ConnectionConfiguration,
    ConnectionConfigurationRecord, ConnectionSettings, FieldProblem, MAX_ADDRESS_INPUT_BYTES,
    MAX_ADDRESS_INPUTS, WatchedSources,
};
use clams_storage_sqlite::api::{ConnectionKind, ConnectionRecord, ConnectionState};

pub(super) fn require_address(
    descriptor: ConnectionDescriptor,
) -> Result<(ConnectionRecord, ConnectionConfigurationRecord), AddressConnectionError> {
    if descriptor.connection.kind != ConnectionKind::Address {
        return Err(AddressConnectionError::WrongConnectionKind);
    }
    if descriptor.connection.state != ConnectionState::Active {
        return Err(AddressConnectionError::InactiveConnection);
    }
    let configuration = descriptor
        .configuration
        .ok_or(AddressConnectionError::MissingConfiguration)?;
    Ok((descriptor.connection, configuration))
}

pub(super) const fn address_settings(
    configuration: &ConnectionConfiguration,
) -> Result<&AddressConnectionConfiguration, AddressConnectionError> {
    match configuration.settings.as_ref() {
        Some(ConnectionSettings::BitcoinAddress(settings)) => Ok(settings),
        Some(
            ConnectionSettings::Nwc(_)
            | ConnectionSettings::CoreLn(_)
            | ConnectionSettings::Lnd(_)
            | ConnectionSettings::Phoenixd(_)
            | ConnectionSettings::LiquidDescriptor(_)
            | ConnectionSettings::BitcoinXpub(_)
            | ConnectionSettings::BitcoinDescriptor(_)
            | ConnectionSettings::Plugin(_)
            | ConnectionSettings::Custom(_)
            | _,
        ) => Err(AddressConnectionError::WrongConnectionKind),
        None => Err(AddressConnectionError::MissingConfiguration),
    }
}

#[doc = r" Canonical settings, the scripts they watch, and those scripts' watched sources."]
#[doc = r" One watched address script."]
pub(super) struct AddressScript {
    pub(super) script: bitcoin::ScriptBuf,
}

type NormalizedAddresses = (
    AddressConnectionConfiguration,
    Vec<AddressScript>,
    WatchedSources,
);

pub(super) fn normalize(
    settings: &AddressConnectionConfiguration,
) -> Result<NormalizedAddresses, AddressConnectionError> {
    settings.check().map_err(ConfigurationRejection::new)?;
    let limits = DefinitionLimits::try_new(MAX_ADDRESS_INPUT_BYTES, MAX_ADDRESS_INPUTS, 1)
        .map_err(AddressConnectionError::rejected)?;
    let encoded = settings
        .addresses
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>();
    let wallet = WalletDefinition::from_addresses(settings.network, &encoded, limits).map_err(
        ConfigurationRejection::caused(ConfigurationReason::field(
            "addresses",
            FieldProblem::Format {
                expected: "Bitcoin addresses for the configured network",
            },
        )),
    )?;
    let range = DerivationRange::try_new(0, 1).map_err(AddressConnectionError::rejected)?;
    let mut addresses = Vec::with_capacity(wallet.len());
    let mut scripts = Vec::with_capacity(wallet.len());
    for member in wallet.members() {
        let canonical = member
            .address()
            .ok_or(AddressConnectionError::InvalidConfiguration)?
            .to_string();
        let script = member
            .derive(range, limits)
            .map_err(AddressConnectionError::rejected)?
            .into_iter()
            .next()
            .ok_or(AddressConnectionError::InvalidConfiguration)?;
        scripts.push(AddressScript {
            script: script.script_pubkey().to_owned(),
        });
        addresses.push(canonical);
    }
    let watched = crate::connections::watched_sources(wallet.members())?;
    Ok((copy_settings(settings, addresses), scripts, watched))
}

fn copy_settings(
    settings: &AddressConnectionConfiguration,
    addresses: Vec<String>,
) -> AddressConnectionConfiguration {
    AddressConnectionConfiguration {
        network: settings.network,
        addresses,
        source_id: settings.source_id,
    }
}
