#![doc = r" Typed ranged-wallet configuration and its chain-archive sync plan."]

mod archive_plan;
mod chain_archive;
mod config;
mod error;
mod provider;
mod types;
mod workflow;

pub(in crate::connections) use archive_plan::archive_wallet;
pub(crate) use config::wallet_bip329_origin;
pub use config::{inspect_bitcoin_descriptor, inspect_bitcoin_xpub};
pub use types::{
    BitcoinXpubShape, ConfigureDescriptorConnectionRequest, ConfigureXpubConnectionRequest,
    WalletConnectionError,
};
