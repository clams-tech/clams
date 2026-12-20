#![doc = "Wallet connection request types, including xpub settings replacement."]

use clams_ledger::ConnectionId;
use clams_storage_sqlite::api::catalogue::{
    BitcoinDescriptorConnectionConfiguration, BitcoinXpubConnectionConfiguration, WalletScriptType,
};

#[doc = r" Non-secret network and script-type hints read from an extended public key."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BitcoinXpubShape {
    #[doc = r" Whether the key version bytes encode Bitcoin mainnet (`false` for test networks)."]
    pub mainnet_key: bool,
    #[doc = r" Single-signature script type implied by `ypub`/`upub` or `zpub`/`vpub`, if any."]
    pub implied_script_type: Option<WalletScriptType>,
}

#[doc = r" Replaces one `XPub` connection's typed public-wallet settings."]
#[non_exhaustive]
#[derive(Clone)]
pub struct ConfigureXpubConnectionRequest {
    #[doc = r" Registered `XPub` connection."]
    pub connection_id: ConnectionId,
    #[doc = r" Complete public definition, provider, and discovery policy."]
    pub configuration: BitcoinXpubConnectionConfiguration,
}

impl ConfigureXpubConnectionRequest {
    #[doc = r" Builds a configuration replacement request for an `XPub` connection."]
    #[must_use]
    pub const fn new(
        connection_id: ConnectionId,
        configuration: BitcoinXpubConnectionConfiguration,
    ) -> Self {
        Self {
            connection_id,
            configuration,
        }
    }
}

#[doc = r" Replaces one descriptor connection's typed public-wallet settings."]
#[non_exhaustive]
#[derive(Clone)]
pub struct ConfigureDescriptorConnectionRequest {
    #[doc = r" Registered descriptor connection."]
    pub connection_id: ConnectionId,
    #[doc = r" Complete public definition, provider, and discovery policy."]
    pub configuration: BitcoinDescriptorConnectionConfiguration,
}

impl ConfigureDescriptorConnectionRequest {
    #[doc = r" Builds a configuration replacement request for a descriptor connection."]
    #[must_use]
    pub const fn new(
        connection_id: ConnectionId,
        configuration: BitcoinDescriptorConnectionConfiguration,
    ) -> Self {
        Self {
            connection_id,
            configuration,
        }
    }
}

pub use super::error::WalletConnectionError;
