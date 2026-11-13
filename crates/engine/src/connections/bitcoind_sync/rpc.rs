#![doc = "Batched Bitcoin Core RPC view: block hashes and verbose blocks."]

use bitcoin::{BlockHash, Txid, hashes::Hash as _};
use clams_bitcoind::{BatchResponse, Client};
use clams_source::bitcoin_rpc::{
    Request, Response, TransactionDetail, VerboseBlock, decode_block_batch, decode_response,
    split_batch,
};
use clams_storage_sqlite::ChainTip;
use serde_json::Value;

use super::{cursor::tip_of, error::BitcoindSyncError};

#[doc = "Heights asked for in one `getblockhash` batch."]
const HASHES_PER_BATCH: usize = 256;

#[doc = "Blocks asked for in one verbose `getblock` batch."]
pub(super) const BLOCKS_PER_BATCH: usize = 8;

#[cfg(debug_assertions)]
fn fetch_traced(
    client: &Client,
    requests: &[Request],
) -> Result<BatchResponse, clams_bitcoind::Error> {
    let span = tracing::info_span!(
        target: "clams::diagnostics",
        "clams_operation",
        operation = "provider_fetch",
        stage = "acquire",
        provider = "bitcoin_rpc",
        outcome_class = tracing::field::Empty,
        work_items = u64::try_from(requests.len()).unwrap_or(u64::MAX),
    );
    let answered = span.in_scope(|| client.fetch_batch(requests, None));
    span.record(
        "outcome_class",
        if answered.is_ok() {
            "succeeded"
        } else {
            "failed"
        },
    );
    answered
}

#[cfg(not(debug_assertions))]
fn fetch_traced(
    client: &Client,
    requests: &[Request],
) -> Result<BatchResponse, clams_bitcoind::Error> {
    client.fetch_batch(requests, None)
}

#[doc = "The node's best chain and whether its block filter index can answer `scanblocks`."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Chain {
    pub(super) tip: ChainTip,
    pub(super) filtered: bool,
}

#[doc = "Batched, decoding view of one Bitcoin Core client."]
#[doc = ""]
#[doc = "The session never re-hashes blocks or transactions and never fetches a spent output separately."]
pub(super) struct Rpc<'a> {
    client: &'a Client,
    max_response_bytes: usize,
}

impl<'a> Rpc<'a> {
    pub(super) const fn new(client: &'a Client, max_response_bytes: usize) -> Self {
        Self {
            client,
            max_response_bytes,
        }
    }

    fn fetch(&self, requests: &[Request]) -> Result<BatchResponse, BitcoindSyncError> {
        let reply = fetch_traced(self.client, requests)?;
        if !(200..300).contains(&reply.status) {
            return Err(BitcoindSyncError::HttpStatus(reply.status));
        }
        Ok(reply)
    }

    fn batch(&self, requests: &[Request]) -> Result<Vec<Response>, BitcoindSyncError> {
        let reply = self.fetch(requests)?;
        split_batch(&reply.body, requests.len())?
            .iter()
            .zip(requests)
            .map(|(body, request)| {
                Ok(decode_response(request, body, self.max_response_bytes)?.response)
            })
            .collect()
    }

    pub(super) fn chain(&self) -> Result<Chain, BitcoindSyncError> {
        let answers =
            self.batch(&[Request::GetBlockchainInfo, Request::GetBlockFilterIndexInfo])?;
        match answers.as_slice() {
            [
                Response::BlockchainInfo {
                    height,
                    best_block_hash,
                    ..
                },
                Response::BlockFilterIndex(index),
            ] => Ok(Chain {
                tip: tip_of(*height, *best_block_hash),
                filtered: index.as_ref().is_some_and(|index| index.synced),
            }),
            _ => Err(BitcoindSyncError::Rejected),
        }
    }

    pub(super) fn hashes_at(&self, heights: &[u32]) -> Result<Vec<BlockHash>, BitcoindSyncError> {
        let mut hashes = Vec::with_capacity(heights.len());
        for chunk in heights.chunks(HASHES_PER_BATCH) {
            let requests: Vec<Request> = chunk
                .iter()
                .map(|height| Request::GetBlockHash { height: *height })
                .collect();
            for answer in self.batch(&requests)? {
                let Response::BlockHash(hash) = answer else {
                    return Err(BitcoindSyncError::Rejected);
                };
                hashes.push(hash);
            }
        }
        Ok(hashes)
    }

    #[doc = "Fetches each transaction with its containing block, in batches."]
    pub(super) fn transaction_details(
        &self,
        txids: &[Txid],
    ) -> Result<Vec<TransactionDetail>, BitcoindSyncError> {
        let mut details = Vec::with_capacity(txids.len());
        for chunk in txids.chunks(HASHES_PER_BATCH) {
            let requests: Vec<Request> = chunk
                .iter()
                .map(|txid| Request::GetTransactionDetail {
                    txid: *txid,
                    block: None,
                })
                .collect();
            for answer in self.batch(&requests)? {
                let Response::TransactionDetail(detail) = answer else {
                    return Err(BitcoindSyncError::Rejected);
                };
                details.push(detail);
            }
        }
        Ok(details)
    }

    #[doc = "Reads the height of each block hash, in batches."]
    pub(super) fn heights_of(&self, hashes: &[BlockHash]) -> Result<Vec<u32>, BitcoindSyncError> {
        let mut heights = Vec::with_capacity(hashes.len());
        for chunk in hashes.chunks(HASHES_PER_BATCH) {
            let requests: Vec<Request> = chunk
                .iter()
                .map(|hash| Request::GetBlockHeaderInfo { hash: *hash })
                .collect();
            for answer in self.batch(&requests)? {
                let Response::BlockHeaderInfo { height, .. } = answer else {
                    return Err(BitcoindSyncError::Rejected);
                };
                heights.push(height);
            }
        }
        Ok(heights)
    }

    pub(super) fn scan(
        &self,
        objects: &[Value],
        start_height: u32,
        stop_height: u32,
    ) -> Result<Vec<BlockHash>, BitcoindSyncError> {
        let request = Request::ScanBlocks {
            objects: objects.to_vec(),
            start_height,
            stop_height,
        };
        match self.batch(std::slice::from_ref(&request))?.as_slice() {
            [Response::ScanBlocks(scan)] if scan.completed => Ok(scan.relevant_blocks.clone()),
            _ => Err(BitcoindSyncError::Rejected),
        }
    }

    pub(super) fn blocks(
        &self,
        hashes: &[BlockHash],
    ) -> Result<Vec<VerboseBlock>, BitcoindSyncError> {
        let requests: Vec<Request> = hashes
            .iter()
            .map(|hash| Request::GetBlockVerbose { hash: *hash })
            .collect();
        let reply = self.fetch(&requests)?;
        Ok(decode_block_batch(&reply.body, requests.len())?)
    }
}

pub(super) fn hash_bytes(hash: BlockHash) -> [u8; 32] {
    hash.to_byte_array()
}
