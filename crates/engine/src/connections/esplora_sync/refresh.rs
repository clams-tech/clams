#![doc = "Refreshes a complete Esplora scan, paging only changed scripts."]

use bitcoin::Txid;
use clams_storage_sqlite::{
    ChainHeader, ScanCompletion, StopReason, StoredFrontier, WatchedScript,
};

use super::{
    error::EsploraSyncError,
    fold::{Harvest, Status, watched},
    session::Session,
    sync::EsploraSyncSpec,
};
use crate::connections::chain_sync::{
    ChainSyncKind, ChainSyncOutcome, MemberProgress, WatchedPages, chain_tip, reopen,
    tip_advance_frontier,
};

#[doc = "How a refresh of a complete scan ended."]
pub(super) enum Refreshed {
    Done(ChainSyncOutcome),
    Rescan,
}

impl Session<'_> {
    #[doc = "Probes a complete scan: count every watched script, page only the changed ones back to their"]
    #[doc = "stored newest transaction. A count that fell or a stored transaction that vanished asks for a rescan."]
    pub(super) fn refresh(
        &mut self,
        spec: &EsploraSyncSpec<'_>,
        stop: &mut impl FnMut() -> Option<StopReason>,
        tip: &ChainHeader,
        stored: &StoredFrontier,
        members: &mut [MemberProgress],
    ) -> Result<Refreshed, EsploraSyncError> {
        let chunk_size = usize::try_from(spec.limits.scripts_per_round)?;
        let mut pages = WatchedPages::new(self.connection);
        while let Some(page) = pages.next_page(self.store)? {
            for chunk in page.chunks(chunk_size) {
                if let Some(reason) = stop() {
                    return Ok(Refreshed::Done(ChainSyncOutcome::refresh_early(
                        ChainSyncKind::Refresh,
                        stored,
                        chain_tip(tip),
                        self.stats,
                        reason,
                    )));
                }
                if !self.refresh_chunk(chunk, stored, members)? {
                    return Ok(Refreshed::Rescan);
                }
            }
        }
        if stored.frontier.tip != Some(chain_tip(tip)) {
            let mut checkpoint = self.checkpoint(&Harvest::default())?;
            checkpoint.frontier = Some(tip_advance_frontier(chain_tip(tip), stored));
            checkpoint.completion = Some(ScanCompletion {
                completed_at: spec.completed_at,
            });
            self.commit(&mut checkpoint)?;
        }
        Ok(Refreshed::Done(ChainSyncOutcome::finished(
            ChainSyncKind::Refresh,
            stored.frontier.coverage,
            stored.frontier.stop_reason,
            chain_tip(tip),
            self.stats,
        )))
    }

    fn refresh_chunk(
        &mut self,
        chunk: &[WatchedScript],
        stored: &StoredFrontier,
        members: &mut [MemberProgress],
    ) -> Result<bool, EsploraSyncError> {
        let scripts: Vec<&[u8]> = chunk.iter().map(|row| row.script.as_slice()).collect();
        let counts = self.rpc.counts(&scripts)?;
        self.queried(chunk.len())?;
        let mut changed = Vec::new();
        for (row, count) in chunk.iter().zip(counts) {
            let known = row.status.as_deref().and_then(Status::decode);
            if count < known.map_or(0, |status| status.count) {
                return Ok(false);
            }
            if count > known.map_or(0, |status| status.count) {
                changed.push((row, known, count));
            }
        }
        if changed.is_empty() {
            return Ok(true);
        }
        let wanted: Vec<(&[u8], Option<Txid>)> = changed
            .iter()
            .map(|(row, known, _)| (row.script.as_slice(), known.map(|status| status.newest)))
            .collect();
        let histories = self.rpc.histories(&wanted)?;
        let mut harvest = Harvest::default();
        let mut rows = Vec::with_capacity(changed.len());
        for ((row, known, count), history) in changed.iter().zip(histories) {
            if known.is_some() && !history.anchored {
                return Ok(false);
            }
            let newest = history
                .entries
                .first()
                .map(|observed| observed.txid)
                .or(known.map(|status| status.newest));
            let status = newest.map(|newest| Status {
                count: *count,
                newest,
            });
            rows.push(watched(row.member, row.index, &row.script, status));
            harvest.absorb(history.entries);
        }
        let mut checkpoint = self.checkpoint(&harvest)?;
        checkpoint.frontier = reopen(
            members,
            changed.iter().map(|(row, _, _)| (row.member, row.index)),
            stored,
        );
        checkpoint.watched_scripts = rows;
        self.commit(&mut checkpoint)?;
        Ok(true)
    }
}
