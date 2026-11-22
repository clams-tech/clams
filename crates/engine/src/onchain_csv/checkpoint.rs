#![doc = "Assembles the bounded native chain facts of a Bitcoin CSV checkpoint."]

use clams_storage_sqlite::{
    ChainCheckpoint, ChainHeader, ChainTransaction, ConnectionTransaction,
    api::catalogue::MAX_ADDRESS_INPUTS,
};
use std::collections::{BTreeMap, BTreeSet};

use super::{OnchainCsvError, OnchainCsvRequest, wallet::Wallet};
use crate::{EngineRead, connections::chain_sync::Found};

pub(super) struct Builder {
    checkpoint: ChainCheckpoint,
    headers: BTreeMap<u32, ChainHeader>,
}

impl Builder {
    pub(super) fn new(request: &OnchainCsvRequest<'_>) -> Self {
        Self {
            checkpoint: ChainCheckpoint::new(request.connection_id, request.network),
            headers: BTreeMap::new(),
        }
    }

    pub(super) fn push(&mut self, found: Found) -> Result<(), OnchainCsvError> {
        let block = found.block.ok_or(OnchainCsvError::Invalid(
            "imported transaction is not confirmed",
        ))?;
        self.checkpoint.transactions.push(ChainTransaction {
            txid: found.txid,
            bytes: found.bytes,
        });
        self.checkpoint
            .connection_transactions
            .push(ConnectionTransaction {
                txid: found.txid,
                height: block.height,
            });
        if self
            .headers
            .insert(block.height, block.clone())
            .is_some_and(|earlier| earlier.hash != block.hash || earlier.time != block.time)
        {
            return Err(OnchainCsvError::Invalid(
                "the statement reports conflicting blocks at one height",
            ));
        }
        Ok(())
    }

    pub(super) fn finish(
        mut self,
        read: &EngineRead<'_>,
        wallet: Wallet,
    ) -> Result<ChainCheckpoint, OnchainCsvError> {
        let checkpoint = &mut self.checkpoint;
        checkpoint.headers = self.headers.into_values().collect();
        if !checkpoint.transactions.is_empty() && !wallet.address_scripts.is_empty() {
            let known: BTreeSet<_> = read
                .engine()
                .store
                .watched_scripts_page(checkpoint.connection_id, None, MAX_ADDRESS_INPUTS)?
                .into_iter()
                .map(|script| (script.member, script.index))
                .collect();
            checkpoint.watched_scripts = wallet
                .address_scripts
                .into_iter()
                .filter(|script| !known.contains(&(script.member, script.index)))
                .collect();
        }
        Ok(self.checkpoint)
    }
}
