#![doc = "Rescans watched scripts after a reorg and replaces rows the new best chain moved or dropped."]

use std::collections::BTreeMap;

use bitcoin::Txid;
use clams_storage_sqlite::{
    ChainCheckpoint, ChainHeader, FrontierUpdate, ScanCompletion, StopReason, StoredFrontier,
    WatchedScript,
};

use super::{
    error::EsploraSyncError,
    fold::{Harvest, status_of, watched},
    session::Session,
    sync::EsploraSyncSpec,
};
use crate::connections::chain_sync::{
    ChainSyncKind, ChainSyncOutcome, MemberProgress, WatchedPages, chain_tip, checkpoint_due,
    fork_start, reopen, vanished,
};

#[doc = "What a reorg rescan carries between checkpoints."]
#[derive(Default)]
struct Rescan {
    #[doc = "First height whose block the new best chain may have replaced."]
    fork: u32,
    #[doc = "Rows the new best chain holds at or above the fork, kept until the vanished ones are known."]
    seen: BTreeMap<Txid, u32>,
    #[doc = "Block coordinates at or above the fork, written with the new tip."]
    replaced: BTreeMap<u32, ChainHeader>,
    harvest: Harvest,
    watched: Vec<WatchedScript>,
    scripts: usize,
    used: Vec<(u32, u32)>,
}

impl Rescan {
    #[doc = "Moves what the new best chain holds at or above the fork out of the harvest."]
    fn defer(&mut self) {
        let fork = self.fork;
        self.seen.extend(
            self.harvest
                .confirmed
                .iter()
                .filter(|(_, height)| **height >= fork),
        );
        self.replaced.extend(self.harvest.take_headers_from(fork));
    }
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
        spec: &EsploraSyncSpec<'_>,
        stop: &mut impl FnMut() -> Option<StopReason>,
        tip: &ChainHeader,
        stored: &StoredFrontier,
        members: &mut [MemberProgress],
    ) -> Result<ChainSyncOutcome, EsploraSyncError> {
        let chunk_size = usize::try_from(spec.limits.scripts_per_round)?;
        let ceiling = stored
            .frontier
            .tip
            .map_or(tip.height, |old| old.height.min(tip.height));
        let mut rescan = Rescan {
            fork: fork_start(self.store, self.network, ceiling, |heights| {
                self.rpc.hashes_at(heights)
            })?,
            ..Rescan::default()
        };
        let mut pages = WatchedPages::new(self.connection);
        while let Some(page) = pages.next_page(self.store)? {
            for chunk in page.chunks(chunk_size) {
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
                    rescan.harvest.confirmed.len(),
                    spec.limits.scripts_per_checkpoint,
                ) {
                    let mut checkpoint = self.rescanned(&mut rescan)?;
                    self.commit(&mut checkpoint)?;
                }
            }
        }
        let mut checkpoint = self.rescanned(&mut rescan)?;
        checkpoint.removed_transactions = vanished(
            self.store,
            self.connection,
            self.network,
            rescan.fork,
            &rescan.seen,
        )?;
        checkpoint.headers.extend(rescan.replaced.into_values());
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
        Ok(ChainSyncOutcome::finished(
            ChainSyncKind::Reorg,
            stored.frontier.coverage,
            stored.frontier.stop_reason,
            chain_tip(tip),
            self.stats,
        ))
    }

    #[doc = "The checkpoint of the rescanned rows and scripts, without the headers at or above the fork."]
    fn rescanned(&mut self, rescan: &mut Rescan) -> Result<ChainCheckpoint, EsploraSyncError> {
        rescan.defer();
        let mut checkpoint = self.checkpoint(&std::mem::take(&mut rescan.harvest))?;
        checkpoint.watched_scripts = std::mem::take(&mut rescan.watched);
        rescan.scripts = 0;
        Ok(checkpoint)
    }

    fn rescan_chunk(
        &mut self,
        chunk: &[WatchedScript],
        rescan: &mut Rescan,
    ) -> Result<(), EsploraSyncError> {
        let wanted: Vec<(&[u8], Option<Txid>)> = chunk
            .iter()
            .map(|row| (row.script.as_slice(), None))
            .collect();
        let histories = self.rpc.histories(&wanted)?;
        self.queried(chunk.len())?;
        rescan.scripts = rescan.scripts.saturating_add(chunk.len());
        for (row, history) in chunk.iter().zip(histories) {
            let status = status_of(&history)?;
            if rescan.harvest.absorb(history.entries) {
                rescan.used.push((row.member, row.index));
            }
            let fresh = watched(row.member, row.index, &row.script, status);
            if fresh.status != row.status {
                rescan.watched.push(fresh);
            }
        }
        Ok(())
    }
}
