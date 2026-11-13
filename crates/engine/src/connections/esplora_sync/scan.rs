#![doc = "Scans or resumes an initial Esplora discovery with the gap limit applied per window."]

use bitcoin::Txid;
use clams_storage_sqlite::{
    ChainHeader, Coverage, FrontierUpdate, ScanCompletion, StopReason, WatchedScript,
};

use super::{
    error::EsploraSyncError,
    fold::{Harvest, History, status_of, watched},
    session::Session,
    sync::{EsploraSyncSpec, finished},
};
use crate::connections::chain_sync::{
    ChainSyncKind, ChainSyncOutcome, DeriveError, MemberProgress, ScriptEntry, Window, chain_tip,
    checkpoint_due, plan_round, verdict,
};

type Derive<'a> = dyn FnMut(u32, u32, u32) -> Result<Vec<ScriptEntry>, DeriveError> + 'a;

fn derive_windows(
    windows: &[Window],
    derive: &mut Derive<'_>,
) -> Result<Vec<(Window, Vec<ScriptEntry>)>, EsploraSyncError> {
    windows
        .iter()
        .map(|window| Ok((*window, derive(window.member, window.start, window.end)?)))
        .collect()
}

#[doc = "Applies the gap limit to one window's histories, in index order."]
#[doc = ""]
#[doc = "Once the member is done the rest of the window is dropped, so nothing past the stopping point is archived."]
fn fold_window(
    mut progress: MemberProgress,
    scripts: &[ScriptEntry],
    histories: Vec<History>,
    harvest: &mut Harvest,
) -> Result<(MemberProgress, Vec<WatchedScript>), EsploraSyncError> {
    let mut rows = Vec::with_capacity(scripts.len());
    for (entry, history) in scripts.iter().zip(histories) {
        if progress.is_done() {
            break;
        }
        let status = status_of(&history)?;
        if harvest.absorb(history.entries) {
            progress.unused_gap = 0;
        } else {
            progress.unused_gap = progress.unused_gap.saturating_add(1);
        }
        progress.next_index = entry.index.saturating_add(1);
        rows.push(watched(
            progress.spec.member,
            entry.index,
            &entry.script,
            status,
        ));
    }
    Ok((progress, rows))
}

impl Session<'_> {
    fn flush(
        &mut self,
        harvest: &Harvest,
        watched_rows: Vec<WatchedScript>,
        frontier: FrontierUpdate,
        completed_at: Option<u64>,
    ) -> Result<(), EsploraSyncError> {
        let mut checkpoint = self.checkpoint(harvest)?;
        checkpoint.watched_scripts = watched_rows;
        checkpoint.frontier = Some(frontier);
        checkpoint.completion = completed_at.map(|completed_at| ScanCompletion { completed_at });
        self.commit(&mut checkpoint)
    }

    #[doc = "Scans or resumes discovery from `members`, committing one checkpoint per `scripts_per_checkpoint` scripts."]
    pub(super) fn scan(
        &mut self,
        spec: &EsploraSyncSpec<'_>,
        derive: &mut Derive<'_>,
        stop: &mut impl FnMut() -> Option<StopReason>,
        tip: &ChainHeader,
        mut members: Vec<MemberProgress>,
    ) -> Result<ChainSyncOutcome, EsploraSyncError> {
        let mut scanned: u64 = 0;
        let mut harvest = Harvest::default();
        let mut watched_rows = Vec::new();
        loop {
            let windows = plan_round(&members, spec.limits.scripts_per_round);
            let derived = derive_windows(&windows, derive)?;
            let wanted: Vec<(&[u8], Option<Txid>)> = derived
                .iter()
                .flat_map(|(_, scripts)| {
                    scripts.iter().map(|entry| (entry.script.as_slice(), None))
                })
                .collect();
            let mut histories = self.rpc.histories(&wanted)?.into_iter();
            self.queried(wanted.len())?;
            scanned = scanned.saturating_add(u64::try_from(wanted.len())?);
            for (window, scripts) in &derived {
                let mine: Vec<History> = histories.by_ref().take(scripts.len()).collect();
                let progress = members
                    .iter_mut()
                    .find(|progress| progress.spec.member == window.member)
                    .ok_or(EsploraSyncError::Derive(DeriveError::UnknownMember))?;
                let (folded, rows) = fold_window(*progress, scripts, mine, &mut harvest)?;
                *progress = folded;
                watched_rows.extend(rows);
            }
            let (coverage, stop_reason, done) = verdict(
                &members,
                spec.members.iter().any(|member| member.gap_limit.is_some()),
                spec.limits.max_scripts,
                scanned,
                stop(),
            );
            if !done
                && !checkpoint_due(
                    watched_rows.len(),
                    harvest.confirmed.len(),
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
            self.flush(
                &std::mem::take(&mut harvest),
                std::mem::take(&mut watched_rows),
                frontier,
                completed_at,
            )?;
            if done {
                return Ok(finished(
                    ChainSyncKind::Scan,
                    coverage,
                    stop_reason,
                    chain_tip(tip),
                    self.stats,
                ));
            }
        }
    }
}
