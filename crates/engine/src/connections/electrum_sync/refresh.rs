#![doc = "Refreshes a complete Electrum scan by probing script statuses in pipelined rounds."]

use clams_source::electrum::ScriptHash;
use clams_storage_sqlite::{
    ChainHeader, ScanCompletion, StopReason, StoredFrontier, WatchedScript,
};

use super::{
    error::ElectrumSyncError,
    fold::{Confirmed, merge_confirmed, watched_script},
    session::Session,
    sync::ElectrumSyncSpec,
};
use crate::connections::chain_sync::{
    ChainSyncKind, ChainSyncOutcome, MemberProgress, ScriptEntry, WatchedPages, chain_tip, reopen,
    tip_advance_frontier,
};

#[doc = "Scripts subscribed or queried in one pipelined round trip."]
const REFRESH_CHUNK: usize = clams_electrum::MAX_BATCH_REQUESTS;

fn hash_of(script: &WatchedScript) -> ScriptHash {
    ScriptHash::from_script(bitcoin::Script::from_bytes(&script.script))
}

impl Session<'_> {
    #[doc = "Probes a complete scan: subscribe watched scripts, re-history only the changed ones."]
    pub(super) fn refresh(
        &mut self,
        spec: &ElectrumSyncSpec<'_>,
        stop: &mut impl FnMut() -> Option<StopReason>,
        tip: &ChainHeader,
        stored: &StoredFrontier,
        members: &mut [MemberProgress],
    ) -> Result<ChainSyncOutcome, ElectrumSyncError> {
        let mut pages = WatchedPages::new(self.connection);
        while let Some(page) = pages.next_page(self.store)? {
            for chunk in page.chunks(REFRESH_CHUNK) {
                if let Some(reason) = stop() {
                    return Ok(ChainSyncOutcome::refresh_early(
                        ChainSyncKind::Refresh,
                        stored,
                        chain_tip(tip),
                        self.stats,
                        reason,
                    ));
                }
                self.refresh_chunk(chunk, tip, stored, members)?;
            }
        }
        if stored.frontier.tip != Some(chain_tip(tip)) {
            let mut checkpoint = self.checkpoint();
            checkpoint.frontier = Some(tip_advance_frontier(chain_tip(tip), stored));
            checkpoint.completion = Some(ScanCompletion {
                completed_at: spec.completed_at,
            });
            self.commit(&mut checkpoint)?;
        }
        Ok(ChainSyncOutcome::new(
            ChainSyncKind::Refresh,
            stored.frontier.coverage,
            stored.frontier.stop_reason,
            chain_tip(tip),
            self.stats,
        ))
    }

    fn refresh_chunk(
        &mut self,
        chunk: &[WatchedScript],
        tip: &ChainHeader,
        stored: &StoredFrontier,
        members: &mut [MemberProgress],
    ) -> Result<(), ElectrumSyncError> {
        let hashes: Vec<ScriptHash> = chunk.iter().map(hash_of).collect();
        let statuses = self.rpc.statuses(&hashes)?;
        self.stats.scripts_queried = self
            .stats
            .scripts_queried
            .saturating_add(u64::try_from(hashes.len())?);
        let changed: Vec<&WatchedScript> = chunk
            .iter()
            .zip(&statuses)
            .filter(|(script, status)| &script.status != *status)
            .map(|(script, _)| script)
            .collect();
        if changed.is_empty() {
            return Ok(());
        }
        let changed_hashes: Vec<ScriptHash> =
            changed.iter().map(|script| hash_of(script)).collect();
        let histories = self.rpc.histories(&changed_hashes)?;
        let mut confirmed = Confirmed::new();
        let mut checkpoint = self.checkpoint();
        let mut used = Vec::new();
        for (script, history) in changed.iter().zip(&histories) {
            if merge_confirmed(&mut confirmed, history)? {
                used.push((script.member, script.index));
            }
            let entry = ScriptEntry {
                index: script.index,
                script: script.script.clone(),
            };
            checkpoint
                .watched_scripts
                .push(watched_script(script.member, &entry, history)?);
        }
        checkpoint.frontier = reopen(members, used, stored);
        let gathered = self.gather(&confirmed, tip, None)?;
        Self::attach(&mut checkpoint, gathered, &confirmed);
        self.commit(&mut checkpoint)
    }
}
