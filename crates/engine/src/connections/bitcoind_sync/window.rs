#![doc = "One scanblocks pass over a height range and the scripts it looks for."]

use std::collections::{BTreeMap, BTreeSet};

use clams_source::bitcoin_rpc::VerboseBlock;
use clams_storage_sqlite::{MAX_CHECKPOINT_ITEMS, StopReason};
use serde_json::Value;

use super::{
    error::BitcoindSyncError,
    gathered::{Gathered, Lookup},
    rpc::BLOCKS_PER_BATCH,
    session::Session,
};

#[doc = "What one pass over a height range looks for."]
pub(super) struct Pass<'p> {
    pub(super) objects: &'p [Value],
    pub(super) lookup: Option<&'p Lookup>,
    pub(super) filtered: bool,
}

#[doc = "Largest height span of one `scanblocks` call."]
const SCAN_SPAN_BLOCKS: u32 = 10_000;

#[doc = "Bytes one relevant block hash takes in a `scanblocks` reply, quotes and comma included."]
const SCAN_HASH_REPLY_BYTES: usize = 67;

#[doc = "Splits `from..=to` into spans whose `scanblocks` reply fits `max_response_bytes`."]
pub(super) fn spans(from: u32, to: u32, max_response_bytes: usize) -> Vec<(u32, u32)> {
    let fitting = (max_response_bytes.saturating_sub(256) / SCAN_HASH_REPLY_BYTES).max(1);
    let step = u32::try_from(fitting)
        .unwrap_or(SCAN_SPAN_BLOCKS)
        .min(SCAN_SPAN_BLOCKS);
    let mut spans = Vec::new();
    let mut start = from;
    while start <= to {
        let end = start.saturating_add(step.saturating_sub(1)).min(to);
        spans.push((start, end));
        match end.checked_add(1) {
            Some(next) => start = next,
            None => break,
        }
    }
    spans
}

type ScriptLookup = (Lookup, BTreeMap<(u32, u32), Vec<u8>>);

impl Session<'_> {
    fn store_lookup_for_blocks(
        &self,
        blocks: &[VerboseBlock],
    ) -> Result<ScriptLookup, BitcoindSyncError> {
        let scripts: BTreeSet<&[u8]> = blocks
            .iter()
            .flat_map(|block| block.transactions.iter())
            .flat_map(|tx| tx.output_scripts.iter().chain(&tx.spent_scripts))
            .map(Vec::as_slice)
            .collect();
        let all: Vec<&[u8]> = scripts.into_iter().collect();
        let mut lookup = Lookup::new();
        let mut unused = BTreeMap::new();
        for chunk in all.chunks(MAX_CHECKPOINT_ITEMS) {
            for row in self
                .store
                .watched_scripts_for_scripts(self.connection, chunk)?
            {
                let key = (row.member, row.index);
                if row.status.is_none() {
                    unused.insert(key, row.script.clone());
                }
                lookup.insert(row.script, key);
            }
        }
        Ok((lookup, unused))
    }

    #[doc = "Finds the blocks of `from..=to` that may touch the pass and keeps their matching transactions."]
    #[doc = ""]
    #[doc = "Returns early with the facts gathered so far when `stop` asks."]
    pub(super) fn window(
        &mut self,
        pass: &Pass<'_>,
        range: (u32, u32),
        stop: &mut impl FnMut() -> Option<StopReason>,
    ) -> Result<(Gathered, Option<StopReason>), BitcoindSyncError> {
        let (from, to) = range;
        let candidates = if pass.objects.is_empty() {
            Vec::new()
        } else if pass.filtered {
            self.rpc.scan(pass.objects, from, to)?
        } else {
            self.rpc.hashes_at(&(from..=to).collect::<Vec<_>>())?
        };
        let mut gathered = Gathered::default();
        for chunk in candidates.chunks(BLOCKS_PER_BATCH) {
            if let Some(reason) = stop() {
                return Ok((gathered, Some(reason)));
            }
            let blocks = self.rpc.blocks(chunk)?;
            if let Some(lookup) = pass.lookup {
                for block in blocks {
                    gathered.take_block(block, lookup);
                }
            } else {
                let (lookup, unused) = self.store_lookup_for_blocks(&blocks)?;
                for block in blocks {
                    gathered.take_block_with_unused(block, &lookup, Some(&unused));
                }
            }
            self.stats.headers_fetched = self
                .stats
                .headers_fetched
                .saturating_add(u64::try_from(chunk.len())?);
        }
        self.stats.transactions_fetched = self
            .stats
            .transactions_fetched
            .saturating_add(u64::try_from(gathered.transaction_count())?);
        Ok((gathered, None))
    }
}
