#![doc = "Refreshes a complete Bitcoin Core scan over the scripts it already watches."]

use std::collections::BTreeMap;

use clams_storage_sqlite::{
    ChainTip, FrontierUpdate, MAX_CHECKPOINT_ITEMS, MAX_PAGE_ROWS, ScanCompletion, SourceCursor,
    StopReason, StoredFrontier, WatchedScript,
};
use serde_json::Value;

use super::{
    cursor::{SCANNED_STREAM, encode},
    error::BitcoindSyncError,
    gathered::{Gathered, Lookup},
    round::{scan_objects, watched},
    rpc::Chain,
    session::Session,
    sync::{BitcoindSyncSpec, outcome},
    window::{Pass, spans},
};
use crate::connections::chain_sync::{
    ChainPlan, ChainSyncOutcome, MemberProgress, ScriptEntry, ScriptSource, reopen, vanished,
};

#[doc = "The scripts a complete scan already watches."]
struct Watch {
    objects: Vec<Value>,
    lookup: Lookup,
    unused: BTreeMap<(u32, u32), Vec<u8>>,
}

fn is_ranged(plan: &ChainPlan, member: usize) -> bool {
    match &plan.source {
        ScriptSource::Derived(members) => members
            .get(member)
            .is_some_and(clams_bitcoin_wallet::definition::WalletMember::is_ranged),
        ScriptSource::Fixed(_) => false,
    }
}

fn newly_used(watch: &Watch, used: &BTreeMap<(u32, u32), u32>) -> Vec<WatchedScript> {
    used.iter()
        .filter_map(|(key, height)| {
            let script = watch.unused.get(key)?;
            Some(watched(
                key.0,
                &ScriptEntry {
                    index: key.1,
                    script: script.clone(),
                },
                Some(*height),
            ))
        })
        .collect()
}

impl Session<'_> {
    fn watch(&self, plan: &ChainPlan) -> Result<Watch, BitcoindSyncError> {
        let mut lookup = Lookup::new();
        let mut unused = BTreeMap::new();
        let mut ranges: BTreeMap<u32, (u32, u32)> = BTreeMap::new();
        let mut raw: BTreeMap<u32, Vec<ScriptEntry>> = BTreeMap::new();
        let mut after = None;
        loop {
            let page = self
                .store
                .watched_scripts_page(self.connection, after, MAX_PAGE_ROWS)?;
            let Some(last) = page.last() else {
                break;
            };
            after = Some((last.member, last.index));
            for script in page {
                lookup.insert(script.script.clone(), (script.member, script.index));
                if script.status.is_none() {
                    unused.insert((script.member, script.index), script.script.clone());
                }
                let end = script.index.saturating_add(1);
                let range = ranges.entry(script.member).or_insert((script.index, end));
                range.1 = end;
                if !is_ranged(plan, usize::try_from(script.member)?) {
                    raw.entry(script.member).or_default().push(ScriptEntry {
                        index: script.index,
                        script: script.script,
                    });
                }
            }
        }
        let mut objects = Vec::new();
        for (member, (start, end)) in ranges {
            let entries = raw.remove(&member).unwrap_or_default();
            objects.extend(scan_objects(plan, member, start, end, &entries)?);
        }
        Ok(Watch {
            objects,
            lookup,
            unused,
        })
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
            return Ok(outcome(
                crate::connections::chain_sync::ChainSyncKind::Refresh,
                verdict,
                self.stats,
                None,
            ));
        }
        let (kind, start) = self.restart_height(scanned, chain)?;
        let watch = self.watch(spec.plan)?;
        self.stats.scripts_queried = self
            .stats
            .scripts_queried
            .saturating_add(u64::try_from(watch.lookup.len())?);
        let pass = Pass {
            objects: &watch.objects,
            lookup: &watch.lookup,
            filtered: chain.filtered,
        };
        let mut gathered = Gathered::default();
        for range in spans(start, chain.tip.height, spec.limits.max_response_bytes) {
            let mut early = stop();
            if early.is_none() {
                let (more, interrupted) = self.window(&pass, range, stop)?;
                gathered.merge(more);
                early = interrupted;
            }
            if early.is_some() {
                return Ok(outcome(kind, verdict, self.stats, early));
            }
        }
        if gathered.rows.len() > MAX_CHECKPOINT_ITEMS {
            return Err(BitcoindSyncError::LimitExceeded {
                resource: "refresh transactions",
                limit: MAX_CHECKPOINT_ITEMS,
                actual: gathered.rows.len(),
            });
        }
        let mut checkpoint = self.checkpoint();
        checkpoint.removed_transactions = vanished(
            self.store,
            self.connection,
            self.network,
            start,
            &gathered.rows,
        )?;
        checkpoint.watched_scripts = newly_used(&watch, &gathered.used);
        let reopened = reopen(
            members,
            checkpoint
                .watched_scripts
                .iter()
                .map(|script| (script.member, script.index)),
            stored,
        )
        .map_or_else(Vec::new, |update| update.members);
        gathered.attach(&mut checkpoint);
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
