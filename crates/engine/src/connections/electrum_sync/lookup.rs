#![doc = "Fetches transactions by id from an Electrum session with their confirmation coordinates."]

use std::collections::BTreeSet;

use bitcoin::{Transaction, Txid, consensus::deserialize};
use clams_electrum::Client;
use clams_source::electrum::ScriptHash;
use clams_storage_sqlite::ChainHeader;

use super::{error::ElectrumSyncError, rpc::Rpc};
use crate::connections::chain_sync::Found;

#[doc = "Fetches `txids` from one Electrum session: the bytes, then each transaction's confirmation."]
#[doc = ""]
#[doc = "Electrum has no lookup of a transaction's block, so the history of one output script"]
#[doc = "names the height and a block header request names its coordinates. A transaction whose"]
#[doc = "outputs are all `OP_RETURN` or that the server lists as unconfirmed comes back without a block."]
pub(crate) fn lookup_transactions(
    client: &Client,
    max_response_bytes: usize,
    txids: &[Txid],
) -> Result<Vec<Found>, ElectrumSyncError> {
    let rpc = Rpc::new(client, max_response_bytes);
    let fetched = rpc.transactions(txids)?;
    let mut probes = Vec::new();
    for (position, transaction) in fetched.iter().enumerate() {
        let decoded: Transaction = deserialize(&transaction.bytes)?;
        if let Some(output) = decoded
            .output
            .iter()
            .find(|output| !output.script_pubkey.is_op_return())
        {
            probes.push((
                position,
                transaction.txid,
                ScriptHash::from_script(&output.script_pubkey),
            ));
        }
    }
    let hashes: Vec<ScriptHash> = probes.iter().map(|(_, _, hash)| *hash).collect();
    let histories = rpc.histories(&hashes)?;
    let mut heights = vec![None; fetched.len()];
    for ((position, txid, _), history) in probes.iter().zip(&histories) {
        let height = history
            .iter()
            .find(|entry| entry.txid == *txid && entry.confirmed())
            .map(|entry| u32::try_from(entry.height))
            .transpose()?;
        if let Some(slot) = heights.get_mut(*position) {
            *slot = height;
        }
    }
    let distinct: Vec<u32> = heights
        .iter()
        .flatten()
        .copied()
        .collect::<BTreeSet<u32>>()
        .into_iter()
        .collect();
    let headers = rpc.headers(&distinct)?;
    Ok(fetched
        .into_iter()
        .zip(heights)
        .map(|(transaction, height)| Found {
            txid: transaction.txid,
            bytes: transaction.bytes,
            block: height.and_then(|height| block_at(&headers, height)),
            spent: Vec::new(),
        })
        .collect())
}

fn block_at(headers: &[ChainHeader], height: u32) -> Option<ChainHeader> {
    headers
        .iter()
        .find(|header| header.height == height)
        .cloned()
}

#[doc = "Fetches the consensus bytes of `txids` from one Electrum session in one pipelined round."]
pub(crate) fn fetch_transactions(
    client: &Client,
    max_response_bytes: usize,
    txids: &[Txid],
) -> Result<Vec<clams_storage_sqlite::ChainTransaction>, ElectrumSyncError> {
    Rpc::new(client, max_response_bytes).transactions(txids)
}
