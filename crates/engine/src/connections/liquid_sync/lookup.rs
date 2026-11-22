#![doc = "Explicit transaction and confirmation lookup through an existing Liquid sync provider."]

use std::collections::BTreeMap;

use bitcoin::Txid;
use clams_storage_sqlite::LiquidHeader;

use super::{
    LiquidSyncError, LiquidSyncLimits, esplora_rpc::EsploraRpc, provider::Provider, rpc::Rpc,
};
use crate::connections::onchain_source::OnchainClient;

pub(crate) struct LiquidLookup<'client>(Provider<'client>);

impl<'client> LiquidLookup<'client> {
    pub(crate) fn new(
        client: &'client OnchainClient,
        limits: LiquidSyncLimits,
    ) -> Result<Self, LiquidSyncError> {
        match client {
            OnchainClient::Electrum(client) => {
                Ok(Self(Provider::Electrum(Rpc::new(client, limits))))
            }
            OnchainClient::Esplora(client) => Ok(Self(Provider::Esplora(EsploraRpc::new(
                client,
                limits.max_response_bytes,
            )))),
            OnchainClient::BitcoinRpc(_) => Err(LiquidSyncError::Rejected),
        }
    }

    pub(crate) fn transactions(
        &self,
        txids: &[Txid],
    ) -> Result<Vec<(Txid, Vec<u8>)>, LiquidSyncError> {
        self.0.transactions(txids)
    }

    pub(crate) fn confirmations(
        &self,
        wanted: &[Txid],
    ) -> Result<BTreeMap<Txid, LiquidHeader>, LiquidSyncError> {
        match &self.0 {
            Provider::Electrum(_) => Ok(BTreeMap::new()),
            Provider::Esplora(rpc) => rpc.confirmations(wanted),
        }
    }
}
