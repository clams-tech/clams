#![doc = "Fetches transactions by id from Bitcoin Core with their block and header."]

use std::collections::BTreeMap;

use bitcoin::{BlockHash, Txid, consensus::serialize, hashes::Hash as _};
use clams_bitcoind::Client;
use clams_storage_sqlite::ChainHeader;

use super::{error::BitcoindSyncError, rpc::Rpc};
use crate::connections::chain_sync::{Found, prevouts};

#[doc = "Fetches `txids` from Bitcoin Core: each transaction, its containing block and that block's height."]
#[doc = ""]
#[doc = "A node without `-txindex` answers only for wallet transactions; its refusal is the error."]
pub(crate) fn lookup_transactions(
    client: &Client,
    max_response_bytes: usize,
    txids: &[Txid],
) -> Result<Vec<Found>, BitcoindSyncError> {
    let rpc = Rpc::new(client, max_response_bytes);
    let details = rpc.transaction_details(txids)?;
    let mut hashes: Vec<BlockHash> = details
        .iter()
        .filter_map(|detail| detail.block.map(|block| block.hash))
        .collect();
    hashes.sort_unstable();
    hashes.dedup();
    let heights: BTreeMap<BlockHash, u32> = hashes
        .iter()
        .copied()
        .zip(rpc.heights_of(&hashes)?)
        .collect();
    Ok(txids
        .iter()
        .zip(details)
        .map(|(txid, detail)| Found {
            txid: *txid,
            bytes: serialize(&detail.transaction),
            spent: prevouts(detail.spent_outputs),
            block: detail.block.and_then(|block| {
                heights.get(&block.hash).map(|height| ChainHeader {
                    height: *height,
                    hash: block.hash.to_byte_array(),
                    time: block.time,
                    header: None,
                })
            }),
        })
        .collect())
}
