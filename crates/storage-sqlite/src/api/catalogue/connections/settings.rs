#![doc = r" Typed per-kind connection settings and their validation."]

use super::super::{Deserialize, Serialize, StorageError, invalid};
use crate::api::bounded;
use std::fmt;

mod reason;
pub use reason::{ConfigurationReason, ConfigurationRule, FieldProblem};
pub(crate) use reason::{bounded_text, entries, within};
mod core_ln;
mod custom;
pub use core_ln::{CoreLnConnectionConfiguration, CoreLnTransport};
pub use custom::CustomConnectionConfiguration;
mod lightning_node;
pub use lightning_node::LightningNodeSourceNamespace;
mod lnd;
pub use lnd::{LndConnectionConfiguration, LndTransport};
mod phoenixd;
pub use phoenixd::PhoenixdConnectionConfiguration;
mod nwc_namespace;
pub use nwc_namespace::NwcSourceNamespace;
mod nwc;
pub use nwc::NwcConnectionConfiguration;
mod liquid;
pub use liquid::{
    LiquidDerivedScript, LiquidDescriptorConnectionConfiguration, LiquidDescriptorMember,
    MAX_LIQUID_DERIVED_SCRIPTS, MAX_LIQUID_DESCRIPTOR_MEMBERS, liquid_mainnet_genesis,
};
mod plugin;
pub use plugin::PluginConnectionConfiguration;
mod supplied;
pub use supplied::{
    SuppliedAddressConfiguration, SuppliedDescriptorConfiguration,
    SuppliedLiquidDescriptorConfiguration, SuppliedXpubConfiguration,
};
mod wallet;
pub use wallet::{
    BitcoinDescriptorConnectionConfiguration, BitcoinXpubConnectionConfiguration,
    DescriptorWalletDefinition, WalletDiscoveryPolicy, WalletDiscoveryTarget, WalletScriptType,
    XpubOrigin, XpubWalletDefinition, XpubWildcard,
};

#[doc = r" Maximum ranged-wallet members one connection configuration may expand to."]
pub const MAX_WALLET_MEMBERS: usize = 1_024;
#[doc = r" Maximum UTF-8 byte length of one raw fixed-address input."]
pub const MAX_ADDRESS_INPUT_BYTES: usize = 256;
#[doc = r" Maximum fixed Bitcoin address inputs retained for one connection."]
pub const MAX_ADDRESS_INPUTS: usize = 100;
#[doc = r" Maximum UTF-8 byte length of a retained provider endpoint."]
pub const MAX_CONNECTION_ENDPOINT_BYTES: usize = 8192;
#[doc = r" Maximum serialized byte length of one typed connection settings value."]
pub const MAX_CONNECTION_SETTINGS_BYTES: usize = 65536;
#[doc = r" Maximum bytes of one provider response a connection may accept."]
pub const MAX_RESPONSE_BODY_BYTES: usize = 768 * 1024 - 16384;
#[doc = r" Maximum UTF-8 byte length of one retained xpub, descriptor, suffix, or origin path."]
pub const MAX_WALLET_DEFINITION_BYTES: usize = 16 * 1024;
#[doc = r" Maximum number of xpub or descriptor wallet definitions in one connection."]
pub const MAX_WALLET_DEFINITIONS: usize = 1_024;
#[doc = r" Maximum scripts accepted in one ranged-wallet provider batch."]
pub const MAX_WALLET_BATCH_SIZE: u32 = 100;

#[doc = r" Typed, credential-free settings owned by a connection capability."]
#[non_exhaustive]
#[derive(Clone, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub enum ConnectionSettings {
    #[doc = r" Credential-free finite read-only NWC sync settings."]
    Nwc(Box<NwcConnectionConfiguration>),
    #[doc = r" Credential-free Core Lightning REST sync settings."]
    CoreLn(CoreLnConnectionConfiguration),
    #[doc = r" Credential-free LND REST sync settings."]
    Lnd(LndConnectionConfiguration),
    #[doc = r" Credential-free Phoenixd native read sync settings."]
    Phoenixd(Box<PhoenixdConnectionConfiguration>),
    #[doc = r" Public Liquid descriptor sync through a bounded provider feed."]
    LiquidDescriptor(Box<LiquidDescriptorConnectionConfiguration>),
    #[doc = r" Explicit Bitcoin address sync through a bounded provider feed."]
    BitcoinAddress(AddressConnectionConfiguration),
    #[doc = r" Public extended-key wallet discovery."]
    BitcoinXpub(BitcoinXpubConnectionConfiguration),
    #[doc = r" Public Bitcoin descriptor wallet discovery."]
    BitcoinDescriptor(BitcoinDescriptorConnectionConfiguration),
    #[doc = r" A Custom connection's saved statement mapping."]
    Custom(CustomConnectionConfiguration),
    #[doc = r" A plugin connection's endpoint and options; its credential and CA are connection material"]
    #[doc = r" and its plugin is the connection's own `plugin_id`."]
    Plugin(PluginConnectionConfiguration),
}

impl ConnectionSettings {
    pub(super) fn validate(&self) -> Result<(), StorageError> {
        match self {
            Self::Nwc(configuration) => configuration.validate()?,
            Self::CoreLn(configuration) => configuration.validate()?,
            Self::Lnd(configuration) => configuration.validate()?,
            Self::Phoenixd(configuration) => configuration.validate()?,
            Self::LiquidDescriptor(configuration) => configuration.validate()?,
            Self::BitcoinAddress(configuration) => configuration.validate()?,
            Self::BitcoinXpub(configuration) => configuration.validate()?,
            Self::BitcoinDescriptor(configuration) => configuration.validate()?,
            Self::Plugin(configuration) => configuration.check()?,
            Self::Custom(configuration) => configuration.check()?,
        }
        let maximum = u64::try_from(MAX_CONNECTION_SETTINGS_BYTES).map_err(
            StorageError::invalid_because("connection settings byte bound is not representable"),
        )?;
        let actual = u64::try_from(MAX_CONNECTION_SETTINGS_BYTES.saturating_add(1)).map_err(
            StorageError::invalid_because("connection settings byte bound is not representable"),
        )?;
        match bounded(self, MAX_CONNECTION_SETTINGS_BYTES) {
            Err(StorageError::InvalidInput(_)) => Err(StorageError::LimitExceeded {
                resource: "connection settings bytes",
                maximum,
                actual,
            }),
            other => other,
        }
    }
}

impl fmt::Debug for ConnectionSettings {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Nwc(_) => formatter.write_str("Nwc(<redacted>)"),
            Self::CoreLn(_) => formatter.write_str("CoreLn(<redacted>)"),
            Self::Lnd(_) => formatter.write_str("Lnd(<redacted>)"),
            Self::Phoenixd(_) => formatter.write_str("Phoenixd(<redacted>)"),
            Self::LiquidDescriptor(_) => formatter.write_str("LiquidDescriptor(<redacted>)"),
            Self::BitcoinAddress(_) => formatter.write_str("BitcoinAddress(<redacted>)"),
            Self::BitcoinXpub(_) => formatter.write_str("BitcoinXpub(<redacted>)"),
            Self::BitcoinDescriptor(_) => formatter.write_str("BitcoinDescriptor(<redacted>)"),
            Self::Plugin(_) => formatter.write_str("Plugin(<redacted>)"),
            Self::Custom(configuration) => fmt::Debug::fmt(configuration, formatter),
        }
    }
}

#[doc = r" Bounded raw Address settings. Applications parse values on every use."]
#[derive(Clone, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AddressConnectionConfiguration {
    #[doc = r" Bitcoin network on which the supplied addresses are interpreted by the application."]
    pub network: bitcoin::Network,
    #[doc = r" Bounded ordered raw address strings; storage does not establish their validity or ownership."]
    pub addresses: Vec<String>,
    #[doc = " Explicit source in the onchain catalogue. Its revision is bound into each run."]
    #[serde(with = "super::super::serialization::onchain_source_id")]
    pub source_id: clams_ledger::OnchainSourceId,
}

impl AddressConnectionConfiguration {
    #[doc = r" Checks address count and text bounds."]
    #[doc = r""]
    #[doc = r" Address semantics remain the application's to parse."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the first broken field."]
    pub fn check(&self) -> Result<(), ConfigurationReason> {
        entries("addresses", self.addresses.len(), 1, MAX_ADDRESS_INPUTS)?;
        for address in &self.addresses {
            bounded_text("addresses", address, MAX_ADDRESS_INPUT_BYTES)?;
        }
        Ok(())
    }

    fn validate(&self) -> Result<(), StorageError> {
        Ok(self.check()?)
    }
}

impl fmt::Debug for AddressConnectionConfiguration {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("AddressConnectionConfiguration(<redacted>)")
    }
}
