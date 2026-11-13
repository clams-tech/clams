#![doc = "Resolves the wallet's on-chain source provider."]

use super::{config::NormalizedWallet, error::WalletConnectionError};
use crate::{
    EngineRead,
    connections::onchain_source::{ResolvedOnchainSource, resolve_onchain_source},
};
use clams_ledger::OnchainSourceId;

pub(super) fn require_source(
    read: &EngineRead<'_>,
    wallet: &NormalizedWallet,
) -> Result<(), WalletConnectionError> {
    let Some(raw) = wallet
        .provider
        .source_id
        .as_deref()
        .filter(|value| !value.is_empty())
    else {
        return Ok(());
    };
    resolve_wallet_source(read, raw).map(|_| ())
}

pub(super) fn wallet_source(
    read: &EngineRead<'_>,
    wallet: &NormalizedWallet,
) -> Result<ResolvedOnchainSource, WalletConnectionError> {
    let raw = wallet
        .provider
        .source_id
        .as_deref()
        .filter(|value| !value.is_empty())
        .ok_or(WalletConnectionError::InvalidConfiguration)?;
    resolve_wallet_source(read, raw)
}

fn resolve_wallet_source(
    read: &EngineRead<'_>,
    raw: &str,
) -> Result<ResolvedOnchainSource, WalletConnectionError> {
    let id: OnchainSourceId = raw.parse().map_err(WalletConnectionError::rejected)?;
    let source = resolve_onchain_source(read, id).map_err(WalletConnectionError::rejected)?;
    source.require_chain(clams_storage_sqlite::api::catalogue::OnchainChain::Bitcoin)?;
    Ok(source)
}
