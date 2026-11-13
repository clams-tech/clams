#![doc = "Facts the matched blocks of one Bitcoin Core pass contribute."]

use std::collections::{BTreeMap, HashMap};

use bitcoin::{Txid, hashes::Hash as _};
use clams_source::bitcoin_rpc::VerboseBlock;
use clams_storage_sqlite::{ChainCheckpoint, ChainHeader, ChainTransaction, ConnectionTransaction};

#[doc = "Scripts a pass watches, mapped to their `(member, index)`."]
pub(super) type Lookup = HashMap<Vec<u8>, (u32, u32)>;

#[doc = "Facts the matched blocks of one pass contribute."]
#[derive(Default)]
pub(super) struct Gathered {
    transactions: BTreeMap<Txid, Vec<u8>>,
    headers: BTreeMap<u32, ChainHeader>,
    pub(super) rows: BTreeMap<Txid, u32>,
    pub(super) used: BTreeMap<(u32, u32), u32>,
}

impl Gathered {
    pub(super) fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    pub(super) fn transaction_count(&self) -> usize {
        self.transactions.len()
    }

    pub(super) fn merge(&mut self, other: Self) {
        self.transactions.extend(other.transactions);
        self.headers.extend(other.headers);
        self.rows.extend(other.rows);
        for (script, height) in other.used {
            let newest = self.used.entry(script).or_insert(height);
            *newest = (*newest).max(height);
        }
    }

    #[doc = "Keeps the transactions of `block` that pay or spend a watched script."]
    pub(super) fn take_block(&mut self, block: VerboseBlock, lookup: &Lookup) {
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
