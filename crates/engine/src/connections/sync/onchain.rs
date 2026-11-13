#![doc = "On-chain family adapters of generic connection sync: chain archive and Liquid."]

use super::{
    material::{CapturedRuntimeMaterials, RuntimeMaterialRole},
    model::{ConnectionSyncError, ConnectionSyncInvocation},
};
use crate::connections::onchain_source::{
    OnchainClient, ResolvedOnchainSource, open_onchain_source_client,
    open_onchain_source_client_with_captured_cookie,
};
use clams_ledger::ConnectionId;
use clams_storage_sqlite::api::catalogue::OnchainSourceKind;

pub(super) mod archive;
pub(super) mod liquid;

pub(super) fn unix_seconds(
    invocation: ConnectionSyncInvocation,
) -> Result<u64, ConnectionSyncError> {
    u64::try_from(invocation.observed_at.seconds()).or(Err(ConnectionSyncError::InvalidRequest(
        crate::connections::SyncRequestReason::InvocationTime,
    )))
}

pub(super) fn open_source_client(
    source: &ResolvedOnchainSource,
    maximum_response_bytes: usize,
    materials: &mut CapturedRuntimeMaterials,
    connection_id: ConnectionId,
    proxy: Option<&clams_source::proxy::TorProxy>,
) -> Result<OnchainClient, ConnectionSyncError> {
    let client = if source.settings.kind() == OnchainSourceKind::BitcoinRpc {
        let cookie = captured_cookie(materials, connection_id)?;
        open_onchain_source_client_with_captured_cookie(source, maximum_response_bytes, cookie)
    } else {
        open_onchain_source_client(source, maximum_response_bytes)
    }
    .or(Err(ConnectionSyncError::InvalidConfiguration))?;
    Ok(match client {
        OnchainClient::Electrum(client) => OnchainClient::Electrum(client.with_proxy(proxy)),
        OnchainClient::Esplora(client) => OnchainClient::Esplora(
            client
                .with_proxy(proxy)
                .or(Err(ConnectionSyncError::InvalidConfiguration))?,
        ),
        OnchainClient::BitcoinRpc(client) => OnchainClient::BitcoinRpc(
            client
                .with_proxy(proxy)
                .or(Err(ConnectionSyncError::InvalidConfiguration))?,
        ),
    })
}

#[doc = "Largest chain-source response a Lightning node fill accepts."]
pub(super) const NATIVE_FILL_RESPONSE_BYTES: usize = 64 * 1024 * 1024;

pub(super) fn open_native_client(
    source: &ResolvedOnchainSource,
    materials: &mut CapturedRuntimeMaterials,
    connection_id: ConnectionId,
    proxy: Option<&clams_source::proxy::TorProxy>,
) -> Result<OnchainClient, ConnectionSyncError> {
    open_source_client(
        source,
        NATIVE_FILL_RESPONSE_BYTES,
        materials,
        connection_id,
        proxy,
    )
}

fn captured_cookie(
    materials: &mut CapturedRuntimeMaterials,
    connection_id: ConnectionId,
) -> Result<clams_bitcoind::RpcCookie, ConnectionSyncError> {
    let bytes = materials
        .bytes(connection_id, RuntimeMaterialRole::RpcCookie)
        .ok_or(ConnectionSyncError::InvalidMaterial)?;
    let cookie =
        clams_bitcoind::RpcCookie::parse(bytes).or(Err(ConnectionSyncError::InvalidMaterial))?;
    Ok(cookie)
}
