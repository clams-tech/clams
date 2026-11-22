#![doc = "Derives the prevouts of named transactions from their parent transactions."]


use std::collections::{BTreeMap, BTreeSet};

use bitcoin::{Network, Transaction, Txid, consensus::deserialize};
use clams_storage_sqlite::{ChainPrevout, SqliteStorage};

use super::{ChainFillError, lookup};
use crate::connections::{
    chain_sync::Found,
    electrum_sync::{ElectrumSyncError, fetch_transactions},
    onchain_source::OnchainClient,
};

fn decode(bytes: &[u8]) -> Result<Transaction, ChainFillError> {
    Ok(deserialize(bytes).map_err(ElectrumSyncError::from)?)
}

#[doc = "Fetches the consensus bytes of the requested parent transactions."]
pub(crate) fn fetch_parents(
    client: &OnchainClient,
    max_response_bytes: usize,
    txids: &[Txid],
) -> Result<Vec<(Txid, Vec<u8>)>, ChainFillError> {
    Ok(match client {
        OnchainClient::Electrum(electrum) => {
            fetch_transactions(electrum, max_response_bytes, txids)?
                .into_iter()
                .map(|fetched| (fetched.txid, fetched.bytes))
                .collect()
        }
        OnchainClient::Esplora(_) | OnchainClient::BitcoinRpc(_) => {
            lookup(client, max_response_bytes, txids)?
                .into_iter()
                .map(|found| (found.txid, found.bytes))
                .collect()
        }
    })
}

#[doc = "Reads the stored transactions among `txids` that spend an output with no stored prevout."]
#[doc = ""]
#[doc = "The node supplied these transactions itself, so no chain source reported what they spend."]
#[doc = "A transaction whose every input has a stored prevout is left out, so its parents are never"]
#[doc = "fetched again."]
pub(super) fn held_without_prevouts(
    store: &SqliteStorage,
    network: Network,
    txids: &[Txid],
) -> Result<Vec<Found>, ChainFillError> {
    let mut lacking = Vec::new();
    for txid in txids {
        let Some(bytes) = store.chain_transaction_bytes(network, *txid)? else {
            continue;
        };
        let transaction = decode(&bytes)?;
        let mut unproven = false;
        for input in transaction
            .input
            .iter()
            .filter(|input| !input.previous_output.is_null())
        {
            let point = input.previous_output;
            if store
                .chain_prevout(network, point.txid, point.vout)?
                .is_none()
            {
                unproven = true;
                break;
            }
        }
        if unproven {
            lacking.push(Found {
                txid: *txid,
                bytes,
                block: None,
                spent: Vec::new(),
            });
        }
    }
    Ok(lacking)
}

#[doc = "Fills `spent` of each transaction in `found` from its parents."]
#[doc = ""]
#[doc = "The parents of the inputs are read from the archive when held and otherwise fetched from"]
#[doc = "`client` in one batch. A parent that is itself in `found` is not refetched."]
pub(super) fn attach_prevouts(
    store: &SqliteStorage,
    network: Network,
    (client, max_response_bytes): (&OnchainClient, usize),
    found: &mut [Found],
) -> Result<(), ChainFillError> {
    let mut parents = BTreeMap::new();
    let mut wanted = BTreeSet::new();
    for transaction in found.iter() {
        parents.insert(transaction.txid, decode(&transaction.bytes)?);
    }
    for transaction in parents.values() {
        wanted.extend(
            transaction
                .input
                .iter()
                .filter(|input| !input.previous_output.is_null())
                .map(|input| input.previous_output.txid),
        );
    }
    let mut missing = Vec::new();
    for txid in wanted {
        if parents.contains_key(&txid) {
            continue;
        }
        match store.chain_transaction_bytes(network, txid)? {
            Some(bytes) => {
                parents.insert(txid, decode(&bytes)?);
            }
            None => missing.push(txid),
        }
    }
    if !missing.is_empty() {
        for (txid, bytes) in fetch_parents(client, max_response_bytes, &missing)? {
            parents.insert(txid, decode(&bytes)?);
        }
    }
    for transaction in found.iter_mut() {
        let spender = decode(&transaction.bytes)?;
        transaction.spent = spender
            .input
            .iter()
            .filter(|input| !input.previous_output.is_null())
            .filter_map(|input| {
                let point = input.previous_output;
                let output = parents
                    .get(&point.txid)?
                    .output
                    .get(usize::try_from(point.vout).unwrap_or(usize::MAX))?;
                Some(ChainPrevout {
                    txid: point.txid,
                    vout: point.vout,
                    value: output.value.to_sat(),
                    script: output.script_pubkey.to_bytes(),
                })
            })
            .collect();
    }
    Ok(())
}
