#![doc = "Resolves the bitcoin-chain onchain source a wallet syncs through."]

use super::{config::NormalizedWallet, error::WalletConnectionError};
use crate::{
    EngineRead,
    connections::onchain_source::{ResolvedOnchainSource, resolve_onchain_source},
};
use clams_storage_sqlite::api::catalogue::OnchainChain;

pub(super) fn wallet_source(
    read: &EngineRead<'_>,
    wallet: &NormalizedWallet,
) -> Result<ResolvedOnchainSource, WalletConnectionError> {
    let source =
        resolve_onchain_source(read, wallet.source_id).map_err(WalletConnectionError::rejected)?;
    source.require_chain(OnchainChain::Bitcoin)?;
    Ok(source)
}
