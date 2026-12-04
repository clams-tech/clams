#![doc = "Scans or resumes an initial Bitcoin Core discovery, one checkpoint per pass."]

use std::collections::BTreeMap;

use clams_storage_sqlite::{
    ChainCheckpoint, Coverage, FrontierUpdate, ScanCompletion, SourceCursor, StopReason,
    WatchedScript,
};

use super::{
    cursor::{SCANNED_STREAM, encode},
    error::BitcoindSyncError,
    gathered::Gathered,
    round::{Round, watched},
    rpc::Chain,
    session::Session,
    sync::{BitcoindSyncSpec, outcome},
    window::{Pass, spans},
};
use crate::connections::chain_sync::{ChainSyncKind, ChainSyncOutcome, MemberProgress};

fn fold_round(
    round: &Round,
    members: &mut [MemberProgress],
    used: &BTreeMap<(u32, u32), u32>,
) -> Vec<WatchedScript> {
    let mut archived = Vec::new();
    for (member, entries) in &round.scripts {
        let Some(progress) = members
            .iter_mut()
            .find(|progress| progress.spec.member == *member)
        else {
            continue;
        };
        for entry in entries {
            if progress.is_done() {
                break;
            }
            let newest = used.get(&(*member, entry.index)).copied();
            progress.unused_gap = if newest.is_some() {
                0
            } else {
                progress.unused_gap.saturating_add(1)
            };
            progress.next_index = entry.index.saturating_add(1);
            archived.push(watched(*member, entry, newest));
        }
    }
    archived
}

fn verdict(
    members: &[MemberProgress],
    spec: &BitcoindSyncSpec<'_>,
    scanned: u64,
    interrupt: Option<StopReason>,
) -> (Coverage, StopReason, bool) {
    if members.iter().all(MemberProgress::is_done) {
        let reason = if spec
            .plan
            .members
            .iter()
            .any(|member| member.gap_limit.is_some())
        {
            StopReason::GapSatisfied
        } else {
            StopReason::Completed
        };
        return (Coverage::Complete, reason, true);
    }
    if let Some(reason) = interrupt {
        return (Coverage::Partial, reason, true);
    }
    if scanned >= spec.limits.max_scripts {
        return (Coverage::Partial, StopReason::ScriptCap, true);
    }
    (Coverage::Partial, StopReason::Interrupted, false)
}

impl Session<'_> {
    #[doc = "Scans or resumes discovery from `members`: one chain pass per round, a checkpoint per pass."]
    pub(super) fn scan(
        &mut self,
        spec: &BitcoindSyncSpec<'_>,
        stop: &mut impl FnMut() -> Option<StopReason>,
        chain: Chain,
        mut members: Vec<MemberProgress>,
    ) -> Result<ChainSyncOutcome, BitcoindSyncError> {
        let mut scanned: u64 = 0;
        loop {
            let round = Round::plan(spec.plan, &members)?;
            scanned = scanned.saturating_add(u64::try_from(round.script_count())?);
            self.stats.scripts_queried = self
                .stats
                .scripts_queried
                .saturating_add(u64::try_from(round.script_count())?);
            let pass = Pass {
                objects: &round.objects,
                lookup: Some(&round.lookup),
                filtered: chain.filtered,
            };
            let mut pending = Gathered::default();
            let mut used = BTreeMap::new();
            let mut interrupt = None;
            for range in spans(0, chain.tip.height, spec.limits.max_response_bytes) {
                if interrupt.is_none() {
                    interrupt = stop();
                }
                if interrupt.is_some() {
                    break;
                }
                let (gathered, early) = self.window(&pass, range, stop)?;
                self.flush(&mut pending)?;
                used.extend(gathered.used.clone());
                pending = gathered;
                interrupt = early;
                if interrupt.is_some() {
                    break;
                }
            }
            let archived = if interrupt.is_none() {
                fold_round(&round, &mut members, &used)
            } else {
                Vec::new()
            };
            let (coverage, stop_reason, finished) = verdict(&members, spec, scanned, interrupt);
            let mut checkpoint = self.checkpoint();
            pending.attach(&mut checkpoint);
            checkpoint.watched_scripts = archived;
            checkpoint.frontier = Some(FrontierUpdate {
                members: members.iter().map(MemberProgress::frontier).collect(),
                tip: Some(chain.tip),
                coverage,
                stop_reason,
            });
            if coverage == Coverage::Complete {
                checkpoint.cursors.push(SourceCursor {
                    stream: SCANNED_STREAM.to_owned(),
                    cursor: encode(chain.tip),
                });
                checkpoint.completion = Some(ScanCompletion {
                    completed_at: spec.completed_at,
                });
            }
            self.commit(&mut checkpoint)?;
            if finished {
                return Ok(outcome(
                    ChainSyncKind::Scan,
                    (coverage, stop_reason, chain.tip),
                    self.stats,
                    (coverage == Coverage::Partial).then_some(stop_reason),
                ));
            }
        }
    }

    #[doc = "Commits an earlier span's facts on their own so one pass never holds more than a span."]
    fn flush(&mut self, pending: &mut Gathered) -> Result<(), BitcoindSyncError> {
        if pending.is_empty() {
            return Ok(());
        }
        let mut checkpoint: ChainCheckpoint = self.checkpoint();
        std::mem::take(pending).attach(&mut checkpoint);
        self.commit(&mut checkpoint)
    }
}
