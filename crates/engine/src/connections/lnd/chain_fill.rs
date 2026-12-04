#![doc = "Fills the chain transactions an LND node names in its channel rows but does not supply, from the connection's chain source."]
mod named;
mod parents;

use std::collections::{BTreeMap, BTreeSet};

use bitcoin::{Network, Txid};
use clams_ledger::ConnectionId;
use clams_storage_sqlite::api::StorageError;
use clams_storage_sqlite::{
    ChainCheckpoint, ChainTransaction, ConnectionTransaction, MAX_CHECKPOINT_ITEMS,
};
use thiserror::Error;

pub(crate) use named::{lifecycle_transactions, named_transactions};
pub(crate) use parents::fetch_parents;

use crate::Engine;
use crate::connections::{
    bitcoind_sync::{BitcoindSyncError, lookup_transactions as lookup_bitcoind},
    chain_sync::Found,
    electrum_sync::{ElectrumSyncError, lookup_transactions as lookup_electrum},
    esplora_sync::{EsploraSyncError, lookup_transactions as lookup_esplora},
    onchain_source::OnchainClient,
};

#[doc = "Requests an Esplora lookup keeps in flight."]
const ESPLORA_IN_FLIGHT: usize = 8;

#[doc = "Why the named transactions could not be filled."]
#[derive(Debug, Error)]
pub(crate) enum ChainFillError {
    #[doc = "The Electrum chain source failed."]
    #[error(transparent)]
    Electrum(#[from] ElectrumSyncError),
    #[doc = "The Esplora chain source failed."]
    #[error(transparent)]
    Esplora(#[from] EsploraSyncError),
    #[doc = "The Bitcoin Core chain source failed."]
    #[error(transparent)]
    Bitcoind(#[from] BitcoindSyncError),
    #[doc = "The archive refused a read or checkpoint."]
    #[error("archive storage failed: {0}")]
    Storage(#[from] StorageError),
    #[doc = "A stored channel row could not be read for the transactions it names."]
    #[error("a stored LND channel row could not be read: {0}")]
    Channel(Box<dyn std::error::Error + Send + Sync>),
}

impl ChainFillError {
    fn channel(error: impl std::error::Error + Send + Sync + 'static) -> Self {
        Self::Channel(Box::new(error))
    }
}

#[doc = "What one fill named and committed."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct LndChainFill {
    #[doc = "Transactions the channel rows name that the connection did not yet hold."]
    pub requested: u64,
    #[doc = "Confirmed transactions fetched and committed."]
    pub committed: u64,
}

#[doc = "Looks up the requested transactions through the explicitly selected native provider."]
pub(crate) fn lookup(
    client: &OnchainClient,
    max_response_bytes: usize,
    txids: &[Txid],
) -> Result<Vec<Found>, ChainFillError> {
    Ok(match client {
        OnchainClient::Electrum(client) => lookup_electrum(client, max_response_bytes, txids)?,
        OnchainClient::Esplora(client) => {
            lookup_esplora(client, max_response_bytes, ESPLORA_IN_FLIGHT, txids)?
        }
        OnchainClient::BitcoinRpc(client) => lookup_bitcoind(client, max_response_bytes, txids)?,
    })
}

fn checkpoint(connection_id: ConnectionId, network: Network, found: Vec<Found>) -> ChainCheckpoint {
    let mut checkpoint = ChainCheckpoint::new(connection_id, network);
    let mut headers = BTreeMap::new();
    let mut prevouts = BTreeMap::new();
    for transaction in found {
        let Some(block) = transaction.block else {
            continue;
        };
        checkpoint.transactions.push(ChainTransaction {
            txid: transaction.txid,
            bytes: transaction.bytes,
        });
        checkpoint
            .connection_transactions
            .push(ConnectionTransaction {
                txid: transaction.txid,
                height: block.height,
            });
        headers.insert(block.height, block);
        for prevout in transaction.spent {
            prevouts.insert((prevout.txid, prevout.vout), prevout);
        }
    }
    checkpoint.headers = headers.into_values().collect();
    checkpoint.prevouts = prevouts.into_values().collect();
    checkpoint
}

#[doc = "Fetches the transactions the stored channel rows name and the connection does not hold, then commits them."]
#[doc = ""]
#[doc = "Each missing transaction is requested once from `client` in batches, and each batch of"]
#[doc = "confirmed ones commits as one checkpoint. A transaction the source reports unconfirmed"]
#[doc = "is left out and requested again by the next fill."]
pub(crate) fn fill(
    engine: &mut Engine,
    connection_id: ConnectionId,
    network: Network,
    client: &OnchainClient,
    max_response_bytes: usize,
) -> Result<LndChainFill, ChainFillError> {
    let named = named_transactions(&engine.store, connection_id, max_response_bytes)?;
    let held: BTreeSet<Txid> = engine
        .store
        .lnd_transactions_from(connection_id, 0)?
        .into_iter()
        .collect();
    let missing: Vec<Txid> = named.difference(&held).copied().collect();
    let mut receipt = LndChainFill {
        requested: u64::try_from(missing.len()).unwrap_or(u64::MAX),
        committed: 0,
    };
    for chunk in missing.chunks(MAX_CHECKPOINT_ITEMS) {
        let mut found = lookup(client, max_response_bytes, chunk)?;
        if matches!(client, OnchainClient::Electrum(_)) {
            parents::attach_prevouts(
                &engine.store,
                network,
                (client, max_response_bytes),
                &mut found,
            )?;
        }
        let checkpoint = checkpoint(connection_id, network, found);
        if checkpoint.transactions.is_empty() {
            continue;
        }
        engine.store.write_chain_checkpoint(&checkpoint)?;
        receipt.committed = receipt
            .committed
            .saturating_add(u64::try_from(checkpoint.transactions.len()).unwrap_or(u64::MAX));
    }
    let supplied: Vec<Txid> = named.intersection(&held).copied().collect();
    fill_supplied_prevouts(
        engine,
        connection_id,
        network,
        client,
        max_response_bytes,
        &supplied,
    )?;
    Ok(receipt)
}

#[doc = "Commits the prevouts of named transactions the node supplied itself, such as a cooperative close."]
#[doc = ""]
#[doc = "Only a transaction with an input whose prevout is not stored is considered, and its parents"]
#[doc = "are read from the archive or fetched once from `client`. Each batch commits as one checkpoint"]
#[doc = "of prevouts alone."]
fn fill_supplied_prevouts(
    engine: &mut Engine,
    connection_id: ConnectionId,
    network: Network,
    client: &OnchainClient,
    max_response_bytes: usize,
    supplied: &[Txid],
) -> Result<(), ChainFillError> {
    let mut lacking = parents::held_without_prevouts(&engine.store, network, supplied)?;
    for chunk in lacking.chunks_mut(MAX_CHECKPOINT_ITEMS) {
        parents::attach_prevouts(&engine.store, network, (client, max_response_bytes), chunk)?;
        let mut checkpoint = ChainCheckpoint::new(connection_id, network);
        let prevouts: BTreeMap<_, _> = chunk
            .iter_mut()
            .flat_map(|transaction| std::mem::take(&mut transaction.spent))
            .map(|prevout| ((prevout.txid, prevout.vout), prevout))
            .collect();
        checkpoint.prevouts = prevouts.into_values().collect();
        if !checkpoint.prevouts.is_empty() {
            engine.store.write_chain_checkpoint(&checkpoint)?;
        }
    }
    Ok(())
}
