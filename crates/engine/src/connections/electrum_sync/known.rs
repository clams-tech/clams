#![doc = "Finds transactions and heights the archive does not yet hold."]

use std::collections::BTreeSet;

use bitcoin::{Network, Txid};
use clams_storage_sqlite::{MAX_CHECKPOINT_ITEMS, SqliteStorage};

use super::{error::ElectrumSyncError, fold::Confirmed};

pub(super) fn unknown_txids(
    store: &SqliteStorage,
    network: Network,
    confirmed: &Confirmed,
) -> Result<Vec<Txid>, ElectrumSyncError> {
    let all: Vec<Txid> = confirmed.keys().copied().collect();
    let mut unknown = Vec::new();
    for chunk in all.chunks(MAX_CHECKPOINT_ITEMS) {
        let known = store.known_chain_transactions(network, chunk)?;
        unknown.extend(chunk.iter().copied().filter(|txid| !known.contains(txid)));
    }
    Ok(unknown)
}

pub(super) fn unknown_heights(
    store: &SqliteStorage,
    network: Network,
    heights: &BTreeSet<u32>,
) -> Result<Vec<u32>, ElectrumSyncError> {
    let all: Vec<u32> = heights.iter().copied().collect();
    let mut unknown = Vec::new();
    for chunk in all.chunks(MAX_CHECKPOINT_ITEMS) {
        let known = store.known_chain_heights(network, chunk)?;
        unknown.extend(
            chunk
                .iter()
                .copied()
                .filter(|height| !known.contains(height)),
        );
    }
    Ok(unknown)
}
