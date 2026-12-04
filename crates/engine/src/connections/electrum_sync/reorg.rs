#![doc = "Rescans watched scripts after a reorg and replaces rows the new best chain moved or dropped."]

use std::collections::BTreeSet;

use clams_source::electrum::ScriptHash;
use clams_storage_sqlite::{
    ChainCheckpoint, ChainHeader, FrontierUpdate, ScanCompletion, StopReason, StoredFrontier,
    WatchedScript,
};

use super::{
    error::ElectrumSyncError,
    fold::{Confirmed, confirmed_height, watched_script},
    session::{Pending, Session},
    sync::ElectrumSyncSpec,
};
use crate::connections::chain_sync::{
    ChainSyncKind, ChainSyncOutcome, MemberProgress, ScriptEntry, WatchedPages, chain_tip,
    checkpoint_due, fork_start, reopen, vanished,
};

const RESCAN_CHUNK: usize = clams_electrum::MAX_BATCH_REQUESTS;

#[doc = "What a reorg rescan carries between checkpoints."]
struct Rescan {
    #[doc = "First height whose block the new best chain may have replaced."]
    fork: u32,
    #[doc = "Rows the new best chain holds at or above the fork, kept until the vanished ones are known."]
    seen: Confirmed,
    pending: Pending,
    scripts: usize,
    used: Vec<(u32, u32)>,
}

impl Session<'_> {
    #[doc = "Rescans every watched script and replaces rows the new best chain moved or dropped."]
    #[doc = ""]
    #[doc = "Only rows at or above the fork with the stored headers can have changed, so memory holds those"]
    #[doc = "and one checkpoint of rescanned scripts. Checkpoints commit as they fill; the headers above the"]
    #[doc = "fork, the vanished rows and the new tip commit last, so a sync that stops or fails before then"]
    #[doc = "leaves the old tip and the next one rescans again."]
    pub(super) fn reorg(
        &mut self,
        spec: &ElectrumSyncSpec<'_>,
        stop: &mut impl FnMut() -> Option<StopReason>,
        tip: &ChainHeader,
        stored: &StoredFrontier,
        members: &mut [MemberProgress],
    ) -> Result<ChainSyncOutcome, ElectrumSyncError> {
        let ceiling = stored
            .frontier
            .tip
            .map_or(tip.height, |old| old.height.min(tip.height));
        let fork = fork_start(self.store, self.network, ceiling, |heights| {
            Ok::<_, ElectrumSyncError>(
                self.rpc
                    .headers(heights)?
                    .into_iter()
                    .map(|header| header.hash)
                    .collect(),
            )
        })?;
        let mut rescan = Rescan {
            fork,
            seen: Confirmed::new(),
            pending: Pending::default(),
            scripts: 0,
            used: Vec::new(),
        };
        let mut pages = WatchedPages::new(self.connection);
        while let Some(page) = pages.next_page(self.store)? {
            for chunk in page.chunks(RESCAN_CHUNK) {
                if let Some(reason) = stop() {
                    return Ok(ChainSyncOutcome::refresh_early(
                        ChainSyncKind::Reorg,
                        stored,
                        chain_tip(tip),
                        self.stats,
                        reason,
                    ));
                }
                self.rescan_chunk(chunk, &mut rescan)?;
                if checkpoint_due(
                    rescan.scripts,
                    rescan.pending.confirmed.len(),
                    spec.limits.scripts_per_checkpoint,
                ) {
                    let mut checkpoint =
                        self.rescanned(std::mem::take(&mut rescan.pending), tip, fork)?;
                    self.commit(&mut checkpoint)?;
                    rescan.scripts = 0;
                }
            }
        }
        let mut checkpoint = self.rescanned(rescan.pending, tip, fork)?;
        checkpoint.removed_transactions = vanished(
            self.store,
            self.connection,
            self.network,
            fork,
            &rescan.seen,
        )?;
        let replaced: BTreeSet<u32> = rescan.seen.values().copied().collect();
        checkpoint
            .headers
            .extend(self.headers_at(replaced.into_iter().collect(), tip)?);
        let reopened =
            reopen(members, rescan.used, stored).map_or_else(Vec::new, |update| update.members);
        checkpoint.frontier = Some(FrontierUpdate {
            members: reopened,
            tip: Some(chain_tip(tip)),
            coverage: stored.frontier.coverage,
            stop_reason: stored.frontier.stop_reason,
        });
        checkpoint.completion = Some(ScanCompletion {
            completed_at: spec.completed_at,
        });
        self.commit(&mut checkpoint)?;
        Ok(ChainSyncOutcome::new(
            ChainSyncKind::Reorg,
            stored.frontier.coverage,
            stored.frontier.stop_reason,
            chain_tip(tip),
            self.stats,
        ))
    }

    #[doc = "The checkpoint of rescanned rows and scripts, without the headers at or above the fork."]
    fn rescanned(
        &mut self,
        pending: Pending,
        tip: &ChainHeader,
        fork: u32,
    ) -> Result<ChainCheckpoint, ElectrumSyncError> {
        let gathered = self.gather(&pending.confirmed, tip, Some(fork))?;
        let mut checkpoint = self.checkpoint();
        checkpoint.watched_scripts = pending.watched;
        Self::attach(&mut checkpoint, gathered, &pending.confirmed);
        Ok(checkpoint)
    }

    fn rescan_chunk(
        &mut self,
        chunk: &[WatchedScript],
        rescan: &mut Rescan,
    ) -> Result<(), ElectrumSyncError> {
        let hashes: Vec<ScriptHash> = chunk
            .iter()
            .map(|script| ScriptHash::from_script(bitcoin::Script::from_bytes(&script.script)))
            .collect();
        let histories = self.rpc.histories(&hashes)?;
        self.stats.scripts_queried = self
            .stats
            .scripts_queried
            .saturating_add(u64::try_from(hashes.len())?);
        rescan.scripts = rescan.scripts.saturating_add(chunk.len());
        for (script, history) in chunk.iter().zip(&histories) {
            let mut used = false;
            for entry in history {
                let Some(height) = confirmed_height(entry)? else {
                    continue;
                };
                used = true;
                rescan.pending.confirmed.insert(entry.txid, height);
                if height >= rescan.fork {
                    rescan.seen.insert(entry.txid, height);
                }
            }
            if used {
                rescan.used.push((script.member, script.index));
            }
            let entry = ScriptEntry {
                index: script.index,
                script: script.script.clone(),
            };
            let fresh = watched_script(script.member, &entry, history)?;
            if fresh.status != script.status {
                rescan.pending.watched.push(fresh);
            }
        }
        Ok(())
    }
}
