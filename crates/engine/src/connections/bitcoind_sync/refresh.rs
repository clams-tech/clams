#![doc = "Refreshes a complete Bitcoin Core scan over the scripts it already watches."]

use std::collections::{BTreeMap, BTreeSet};

use bitcoin::Txid;
use clams_storage_sqlite::{
    ChainTip, FrontierUpdate, MAX_CHECKPOINT_ITEMS, ScanCompletion, SourceCursor, StopReason,
    StoredFrontier,
};
use serde_json::Value;

use super::{
    cursor::{SCANNED_STREAM, encode},
    error::BitcoindSyncError,
    gathered::Gathered,
    round::scan_objects,
    rpc::Chain,
    session::Session,
    sync::{BitcoindSyncSpec, outcome},
    window::{Pass, spans},
};
use crate::connections::chain_sync::{
    ChainPlan, ChainSyncKind, ChainSyncOutcome, MemberProgress, ScriptEntry, ScriptSource,
    WatchedPages, reopen, vanished,
};

fn is_ranged(plan: &ChainPlan, member: usize) -> bool {
    match &plan.source {
        ScriptSource::Derived(members) => members
            .get(member)
            .is_some_and(clams_bitcoin_wallet::definition::WalletMember::is_ranged),
        ScriptSource::Fixed(_) => false,
    }
}

impl Session<'_> {
    fn watch_objects(&self, plan: &ChainPlan) -> Result<(Vec<Value>, u64), BitcoindSyncError> {
        let mut ranges: BTreeMap<u32, (u32, u32)> = BTreeMap::new();
        let mut objects = Vec::new();
        let mut count = 0_u64;
        let mut pages = WatchedPages::new(self.connection);
        while let Some(page) = pages.next_page(self.store)? {
            let mut raw: BTreeMap<u32, Vec<ScriptEntry>> = BTreeMap::new();
            for script in page {
                count = count.saturating_add(1);
                let end = script.index.saturating_add(1);
                if is_ranged(plan, usize::try_from(script.member)?) {
                    let range = ranges.entry(script.member).or_insert((script.index, end));
                    range.1 = range.1.max(end);
                } else {
                    raw.entry(script.member).or_default().push(ScriptEntry {
                        index: script.index,
                        script: script.script,
                    });
                }
            }
            for (member, entries) in raw {
                if let (Some(first), Some(last)) = (entries.first(), entries.last()) {
                    objects.extend(scan_objects(
                        plan,
                        member,
                        first.index,
                        last.index.saturating_add(1),
                        &entries,
                    )?);
                }
            }
        }
        for (member, (start, end)) in ranges {
            objects.extend(scan_objects(plan, member, start, end, &[])?);
        }
        Ok((objects, count))
    }

    fn flush_refresh(&mut self, gathered: &mut Gathered) -> Result<(), BitcoindSyncError> {
        while !gathered.is_empty() {
            let mut checkpoint = self.checkpoint();
            gathered.drain_into(MAX_CHECKPOINT_ITEMS, &mut checkpoint);
            self.commit(&mut checkpoint)?;
        }
        Ok(())
    }

    fn drain_removed_tail(
        &mut self,
        removed: &mut Vec<Txid>,
    ) -> Result<Vec<Txid>, BitcoindSyncError> {
        while removed.len() > MAX_CHECKPOINT_ITEMS {
            let tail = removed.split_off(MAX_CHECKPOINT_ITEMS);
            let chunk = std::mem::replace(removed, tail);
            let mut checkpoint = self.checkpoint();
            checkpoint.removed_transactions = chunk;
            self.commit(&mut checkpoint)?;
        }
        Ok(std::mem::take(removed))
    }

    #[doc = "Probes a complete scan and scans again from the restart height when the node's chain moved."]
    pub(super) fn refresh(
        &mut self,
        spec: &BitcoindSyncSpec<'_>,
        stop: &mut impl FnMut() -> Option<StopReason>,
        chain: Chain,
        scanned: ChainTip,
        stored: &StoredFrontier,
        members: &mut [MemberProgress],
    ) -> Result<ChainSyncOutcome, BitcoindSyncError> {
        let verdict = (
            stored.frontier.coverage,
            stored.frontier.stop_reason,
            chain.tip,
        );
        if scanned == chain.tip {
            return Ok(outcome(ChainSyncKind::Refresh, verdict, self.stats, None));
        }
        let (kind, start) = self.restart_height(scanned, chain)?;
        let (objects, queried) = self.watch_objects(spec.plan)?;
        self.stats.scripts_queried = self.stats.scripts_queried.saturating_add(queried);
        let pass = Pass {
            objects: &objects,
            lookup: None,
            filtered: chain.filtered,
        };
        let mut seen: BTreeMap<Txid, u32> = BTreeMap::new();
        let mut all_used: BTreeSet<(u32, u32)> = BTreeSet::new();
        for range in spans(start, chain.tip.height, spec.limits.max_response_bytes) {
            if let Some(reason) = stop() {
                return Ok(outcome(kind, verdict, self.stats, Some(reason)));
            }
            let (mut more, early) = self.window(&pass, range, stop)?;
            seen.extend(more.rows.iter().map(|(txid, height)| (*txid, *height)));
            all_used.extend(more.used.keys().copied());
            self.flush_refresh(&mut more)?;
            if early.is_some() {
                return Ok(outcome(kind, verdict, self.stats, early));
            }
        }
        let mut removed = vanished(self.store, self.connection, self.network, start, &seen)?;
        let final_removed = self.drain_removed_tail(&mut removed)?;
        let mut checkpoint = self.checkpoint();
        checkpoint.removed_transactions = final_removed;
        let reopened =
            reopen(members, all_used, stored).map_or_else(Vec::new, |update| update.members);
        checkpoint.frontier = Some(FrontierUpdate {
            members: reopened,
            tip: Some(chain.tip),
            coverage: stored.frontier.coverage,
            stop_reason: stored.frontier.stop_reason,
        });
        checkpoint.cursors.push(SourceCursor {
            stream: SCANNED_STREAM.to_owned(),
            cursor: encode(chain.tip),
        });
        checkpoint.completion = Some(ScanCompletion {
            completed_at: spec.completed_at,
        });
        self.commit(&mut checkpoint)?;
        Ok(outcome(kind, verdict, self.stats, None))
    }
}
