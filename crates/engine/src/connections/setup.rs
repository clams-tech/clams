#![doc = "Adding or configuring a connection from typed settings and credentials in one write."]

mod error;
mod write;

pub use error::ConnectionSetupError;

use std::fmt;

use clams_storage_sqlite::api::{
    ConnectionKind,
    catalogue::{
        AddressConnectionConfiguration, BitcoinDescriptorConnectionConfiguration,
        BitcoinXpubConnectionConfiguration, CoreLnConnectionConfiguration,
        CustomConnectionConfiguration, LiquidDescriptorConnectionConfiguration,
        LndConnectionConfiguration, PhoenixdConnectionConfiguration,
    },
};

use super::configuring::{ConfigurePlan, Configuring};
use crate::Engine;

#[doc = "The settings one connection kind is configured from."]
#[non_exhaustive]
#[derive(Clone)]
pub enum ConnectionSetup {
    #[doc = "Core Lightning node, network, endpoint and bounds."]
    CoreLn(CoreLnConnectionConfiguration),
    #[doc = "LND node, network, transport, endpoint and bounds."]
    Lnd(LndConnectionConfiguration),
    #[doc = "The wallet's `nostr+walletconnect://` pairing string, which carries the client secret."]
    Nwc(String),
    #[doc = "Phoenixd node, network, endpoint and bounds."]
    Phoenixd(PhoenixdConnectionConfiguration),
    #[doc = "A finite fixed-address scope and its onchain source."]
    Address(AddressConnectionConfiguration),
    #[doc = "A public extended key, its discovery policy and onchain source."]
    XPub(BitcoinXpubConnectionConfiguration),
    #[doc = "Public output descriptors, their discovery policy and onchain source."]
    Descriptor(BitcoinDescriptorConnectionConfiguration),
    #[doc = "Watch-only confidential descriptors and their Liquid onchain source."]
    LiquidDescriptor(LiquidDescriptorConnectionConfiguration),
    #[doc = "The statement mapping every import of a Custom connection reads."]
    Custom(CustomConnectionConfiguration),
}

impl ConnectionSetup {
    #[doc = "The connection kind these settings configure."]
    #[must_use]
    pub const fn kind(&self) -> ConnectionKind {
        match self {
            Self::CoreLn(_) => ConnectionKind::CoreLn,
            Self::Lnd(_) => ConnectionKind::Lnd,
            Self::Nwc(_) => ConnectionKind::Nwc,
            Self::Phoenixd(_) => ConnectionKind::Phoenixd,
            Self::Address(_) => ConnectionKind::Address,
            Self::XPub(_) => ConnectionKind::XPub,
            Self::Descriptor(_) => ConnectionKind::Descriptor,
            Self::LiquidDescriptor(_) => ConnectionKind::LiquidDescriptor,
            Self::Custom(_) => ConnectionKind::Custom,
        }
    }
}

impl fmt::Debug for ConnectionSetup {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "ConnectionSetup({})", self.kind().as_str())
    }
}

impl Engine {
    #[doc = "Validates `setup` for `target` without writing it."]
    pub(crate) fn plan_setup(
        &self,
        target: Configuring<'_>,
        setup: &ConnectionSetup,
    ) -> Result<ConfigurePlan, ConnectionSetupError> {
        Ok(match setup {
            ConnectionSetup::CoreLn(settings) => self.plan_core_ln(target, settings)?,
            ConnectionSetup::Lnd(settings) => self.plan_lnd(target, settings)?,
            ConnectionSetup::Nwc(pairing) => self.plan_nwc(target, pairing)?,
            ConnectionSetup::Phoenixd(settings) => self.plan_phoenixd(target, settings)?,
            ConnectionSetup::Address(settings) => self.plan_address(target, settings)?,
            ConnectionSetup::XPub(settings) => self.plan_xpub(target, settings)?,
            ConnectionSetup::Descriptor(settings) => self.plan_descriptor(target, settings)?,
            ConnectionSetup::LiquidDescriptor(settings) => {
                self.plan_liquid_descriptor(target, settings)?
            }
            ConnectionSetup::Custom(settings) => self.plan_custom(target, settings)?,
        })
    }
}

#[doc = "Rejects `setup` unless it configures a `kind` connection."]
pub(crate) fn require_kind(
    setup: &ConnectionSetup,
    kind: ConnectionKind,
) -> Result<(), ConnectionSetupError> {
    if setup.kind() == kind {
        return Ok(());
    }
    Err(ConnectionSetupError::WrongKind {
        settings: setup.kind().as_str(),
        connection: kind.as_str(),
    })
}
