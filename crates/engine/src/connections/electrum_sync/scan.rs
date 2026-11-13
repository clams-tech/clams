#![doc = "Scans or resumes an initial Electrum discovery, one checkpoint per batch of rounds."]

use clams_source::electrum::ScriptHash;
use clams_storage_sqlite::{ChainHeader, Coverage, FrontierUpdate, ScanCompletion, StopReason};

use super::{
    error::ElectrumSyncError,
    fold::{fold_window, script_hash},
    session::{Pending, Session},
    sync::ElectrumSyncSpec,
};
use crate::connections::chain_sync::{
    ChainSyncKind, ChainSyncOutcome, DeriveError, MemberProgress, ScriptEntry, Window, chain_tip,
    checkpoint_due, plan_round, verdict,
};

fn derive_windows(
    windows: &[Window],
    derive: &mut impl FnMut(u32, u32, u32) -> Result<Vec<ScriptEntry>, DeriveError>,
) -> Result<Vec<(Window, Vec<ScriptEntry>)>, ElectrumSyncError> {
    windows
        .iter()
        .map(|window| Ok((*window, derive(window.member, window.start, window.end)?)))
        .collect()
}

impl Session<'_> {
    fn flush(
        &mut self,
        pending: Pending,
        tip: &ChainHeader,
        frontier: FrontierUpdate,
        completed_at: Option<u64>,
    ) -> Result<(), ElectrumSyncError> {
        let mut checkpoint = self.checkpoint();
        checkpoint.watched_scripts = pending.watched;
        let gathered = self.gather(&pending.confirmed, tip, None)?;
        Self::attach(&mut checkpoint, gathered, &pending.confirmed);
        checkpoint.frontier = Some(frontier);
        checkpoint.completion = completed_at.map(|completed_at| ScanCompletion { completed_at });
        self.commit(&mut checkpoint)
    }

    #[doc = "Scans or resumes discovery from `members`, committing one checkpoint per `scripts_per_checkpoint` scripts."]
    pub(super) fn scan(
        &mut self,
        spec: &ElectrumSyncSpec<'_>,
        derive: &mut impl FnMut(u32, u32, u32) -> Result<Vec<ScriptEntry>, DeriveError>,
        stop: &mut impl FnMut() -> Option<StopReason>,
        tip: &ChainHeader,
        mut members: Vec<MemberProgress>,
    ) -> Result<ChainSyncOutcome, ElectrumSyncError> {
        let mut scanned: u64 = 0;
        let mut pending = Pending::default();
        loop {
            let windows = plan_round(&members, spec.limits.scripts_per_round);
            let derived = derive_windows(&windows, derive)?;
            let hashes: Vec<ScriptHash> = derived
                .iter()
                .flat_map(|(_, scripts)| scripts.iter().map(script_hash))
                .collect();
            let histories = self.rpc.histories(&hashes)?;
            self.stats.scripts_queried = self
                .stats
                .scripts_queried
                .saturating_add(u64::try_from(hashes.len())?);
            scanned = scanned.saturating_add(u64::try_from(hashes.len())?);
            let mut remaining = histories.as_slice();
            for (window, scripts) in &derived {
                let (mine, rest) = remaining.split_at_checked(scripts.len()).ok_or(
                    ElectrumSyncError::ResponseCount {
                        expected: scripts.len(),
                        actual: remaining.len(),
                    },
                )?;
                remaining = rest;
                let progress = members
                    .iter_mut()
                    .find(|progress| progress.spec.member == window.member)
                    .ok_or(DeriveError::UnknownMember)?;
                let folded = fold_window(*progress, scripts, mine, &mut pending.confirmed)?;
                *progress = folded.progress;
                pending.watched.extend(folded.watched);
            }
            let (coverage, stop_reason, finished) = verdict(
                &members,
                spec.members.iter().any(|member| member.gap_limit.is_some()),
                spec.limits.max_scripts,
                scanned,
                stop(),
            );
            if !finished
                && !checkpoint_due(
                    pending.watched.len(),
                    pending.confirmed.len(),
                    spec.limits.scripts_per_checkpoint,
                )
            {
                continue;
            }
            let frontier = FrontierUpdate {
                members: members.iter().map(MemberProgress::frontier).collect(),
                tip: Some(chain_tip(tip)),
                coverage,
                stop_reason,
            };
            let completed_at = (coverage == Coverage::Complete).then_some(spec.completed_at);
            self.flush(std::mem::take(&mut pending), tip, frontier, completed_at)?;
            if finished {
                let outcome = ChainSyncOutcome::new(
                    ChainSyncKind::Scan,
                    coverage,
                    stop_reason,
                    chain_tip(tip),
                    self.stats,
                );
                return Ok(if coverage == Coverage::Partial {
                    outcome.stopped_by(stop_reason)
                } else {
                    outcome
                });
            }
        }
    }
}
