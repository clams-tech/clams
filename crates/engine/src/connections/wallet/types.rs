#![doc = "Wallet connection request types, including xpub settings replacement."]

use clams_ledger::ConnectionId;
use clams_storage_sqlite::api::catalogue::{
    BitcoinDescriptorConnectionConfiguration, BitcoinXpubConnectionConfiguration,
};

#[doc = r" Replaces one `XPub` connection's typed public-wallet settings."]
#[derive(Clone)]
pub struct ConfigureXpubConnectionRequest {
    #[doc = r" Registered `XPub` connection."]
    pub connection_id: ConnectionId,
    #[doc = r" Complete public definition, provider, and discovery policy."]
    pub configuration: BitcoinXpubConnectionConfiguration,
}

#[doc = r" Replaces one descriptor connection's typed public-wallet settings."]
#[derive(Clone)]
pub struct ConfigureDescriptorConnectionRequest {
    #[doc = r" Registered descriptor connection."]
    pub connection_id: ConnectionId,
    #[doc = r" Complete public definition, provider, and discovery policy."]
    pub configuration: BitcoinDescriptorConnectionConfiguration,
}

pub use super::error::WalletConnectionError;
