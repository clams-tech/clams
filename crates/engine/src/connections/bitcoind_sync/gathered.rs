#![doc = "Facts the matched blocks of one Bitcoin Core pass contribute."]

use std::collections::{BTreeMap, BTreeSet, HashMap};

use bitcoin::{Txid, hashes::Hash as _};
use clams_source::bitcoin_rpc::VerboseBlock;
use clams_storage_sqlite::{ChainCheckpoint, ChainHeader, ChainTransaction, ConnectionTransaction};

use super::round::watched;
use crate::connections::chain_sync::ScriptEntry;

#[doc = "Scripts a pass watches, mapped to their `(member, index)`."]
pub(super) type Lookup = HashMap<Vec<u8>, (u32, u32)>;

#[doc = "Facts the matched blocks of one pass contribute."]
#[derive(Default)]
pub(super) struct Gathered {
    transactions: BTreeMap<Txid, Vec<u8>>,
    headers: BTreeMap<u32, ChainHeader>,
    pub(super) rows: BTreeMap<Txid, u32>,
    pub(super) used: BTreeMap<(u32, u32), u32>,
    pub(super) newly_used_scripts: BTreeMap<(u32, u32), Vec<u8>>,
}

impl Gathered {
    pub(super) fn is_empty(&self) -> bool {
        self.rows.is_empty() && self.newly_used_scripts.is_empty()
    }

    pub(super) fn transaction_count(&self) -> usize {
        self.transactions.len()
    }

    #[doc = "Keeps the transactions of `block` that pay or spend a watched script."]
    pub(super) fn take_block(&mut self, block: VerboseBlock, lookup: &Lookup) {
        self.take_block_with_unused(block, lookup, None);
    }

    #[doc = "Keeps matching transactions and records bytes of matched scripts present in `unused`."]
    pub(super) fn take_block_with_unused(
        &mut self,
        block: VerboseBlock,
        lookup: &Lookup,
        unused: Option<&BTreeMap<(u32, u32), Vec<u8>>>,
    ) {
        let mut matched = false;
        for transaction in block.transactions {
            let mut hit = false;
            for script in transaction
                .output_scripts
                .iter()
                .chain(&transaction.spent_scripts)
            {
                if let Some(key) = lookup.get(script) {
                    let newest = self.used.entry(*key).or_insert(block.height);
                    *newest = (*newest).max(block.height);
                    if let Some(unused_bytes) = unused.and_then(|map| map.get(key)) {
                        self.newly_used_scripts
                            .entry(*key)
                            .or_insert_with(|| unused_bytes.clone());
                    }
                    hit = true;
                }
            }
            if hit {
                matched = true;
                self.rows.insert(transaction.txid, block.height);
                self.transactions
                    .insert(transaction.txid, transaction.bytes);
            }
        }
        if matched {
            self.headers.insert(
                block.height,
                ChainHeader {
                    height: block.height,
                    hash: block.hash.to_byte_array(),
                    time: block.time,
                    header: None,
                },
            );
        }
    }

    #[doc = "Moves up to `max_items` of each row kind into `checkpoint`, keeping headers consistent."]
    pub(super) fn drain_into(&mut self, max_items: usize, checkpoint: &mut ChainCheckpoint) {
        let row_keys: Vec<Txid> = self.rows.keys().take(max_items).copied().collect();
        let mut heights = BTreeSet::new();
        for txid in row_keys {
            if let Some(height) = self.rows.remove(&txid) {
                heights.insert(height);
                checkpoint
                    .connection_transactions
                    .push(ConnectionTransaction { txid, height });
            }
            if let Some(bytes) = self.transactions.remove(&txid) {
                checkpoint
                    .transactions
                    .push(ChainTransaction { txid, bytes });
            }
        }
        for height in heights {
            if let Some(header) = self.headers.get(&height) {
                checkpoint.headers.push(header.clone());
            }
        }
        if self.rows.is_empty() {
            self.headers.clear();
        }
        let script_keys: Vec<(u32, u32)> = self
            .newly_used_scripts
            .keys()
            .take(max_items)
            .copied()
            .collect();
        for (member, index) in script_keys {
            if let Some(script) = self.newly_used_scripts.remove(&(member, index)) {
                let height = self.used.get(&(member, index)).copied();
                checkpoint.watched_scripts.push(watched(
                    member,
                    &ScriptEntry { index, script },
                    height,
                ));
            }
        }
    }

    #[doc = "Moves the gathered facts into `checkpoint`."]
    pub(super) fn attach(self, checkpoint: &mut ChainCheckpoint) {
        checkpoint.transactions = self
            .transactions
            .into_iter()
            .map(|(txid, bytes)| ChainTransaction { txid, bytes })
            .collect();
        checkpoint.headers = self.headers.into_values().collect();
        checkpoint.connection_transactions = self
            .rows
            .into_iter()
            .map(|(txid, height)| ConnectionTransaction { txid, height })
            .collect();
    }
}
