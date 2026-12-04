#![doc = "Scan shape of one descriptor member or address script list."]

use super::source::{DeriveError, ScriptEntry};
use clams_storage_sqlite::{
    ChainTip, Coverage, FrontierMember, FrontierUpdate, StopReason, StoredFrontier,
};

#[doc = "Scan shape of one descriptor member or of an address connection's fixed script list."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MemberSpec {
    #[doc = "Member ordinal stored in the scan frontier."]
    pub member: u32,
    #[doc = "Trailing unused scripts that end the member; `None` scans the whole range."]
    pub gap_limit: Option<u32>,
    #[doc = "First included derivation index."]
    pub start: u32,
    #[doc = "Exclusive end of the derivation range."]
    pub end: u32,
}

impl MemberSpec {
    #[doc = "Builds a scan specification for one member or fixed script range."]
    #[must_use]
    pub const fn new(member: u32, gap_limit: Option<u32>, start: u32, end: u32) -> Self {
        Self {
            member,
            gap_limit,
            start,
            end,
        }
    }
}

#[doc = "Resume position of one member inside a scan."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct MemberProgress {
    pub(crate) spec: MemberSpec,
    pub(crate) next_index: u32,
    pub(crate) unused_gap: u32,
}

#[doc = "A contiguous run of one member's indexes to query in the next round."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Window {
    pub(crate) member: u32,
    pub(crate) start: u32,
    pub(crate) end: u32,
}

impl MemberProgress {
    pub(crate) const fn start(spec: MemberSpec) -> Self {
        Self {
            spec,
            next_index: spec.start,
            unused_gap: 0,
        }
    }

    pub(crate) const fn resume(spec: MemberSpec, stored: FrontierMember) -> Self {
        Self {
            spec,
            next_index: stored.next_index,
            unused_gap: stored.unused_gap,
        }
    }

    pub(crate) const fn is_done(&self) -> bool {
        self.next_index >= self.spec.end
            || match self.spec.gap_limit {
                Some(limit) => self.unused_gap >= limit,
                None => false,
            }
    }

    #[doc = "Records that the scanned script at `index` now has history, shortening the trailing unused run."]
    #[doc = ""]
    #[doc = "Returns whether the run shrank, which reopens a gap-limited member a complete scan had closed."]
    pub(crate) fn mark_used(&mut self, index: u32) -> bool {
        let Some(trailing) = self
            .next_index
            .checked_sub(index)
            .and_then(|after| after.checked_sub(1))
        else {
            return false;
        };
        let shrank = trailing < self.unused_gap;
        self.unused_gap = self.unused_gap.min(trailing);
        shrank
    }

    pub(crate) const fn frontier(&self) -> FrontierMember {
        FrontierMember {
            member: self.spec.member,
            next_index: self.next_index,
            unused_gap: self.unused_gap,
        }
    }

    fn wanted(&self) -> u32 {
        let remaining = self.spec.end.saturating_sub(self.next_index);
        match self.spec.gap_limit {
            Some(limit) => remaining.min(limit.saturating_sub(self.unused_gap)),
            None => remaining,
        }
    }
}

#[doc = "Assigns at most `budget` indexes across the unfinished members, in member order."]
#[doc = ""]
#[doc = "A gap-limited member never asks past the first index where its gap could be satisfied."]
pub(crate) fn plan_round(members: &[MemberProgress], budget: u32) -> Vec<Window> {
    let mut left = budget;
    let mut windows = Vec::new();
    for progress in members.iter().filter(|progress| !progress.is_done()) {
        let take = progress.wanted().min(left);
        if take == 0 {
            break;
        }
        windows.push(Window {
            member: progress.spec.member,
            start: progress.next_index,
            end: progress.next_index.saturating_add(take),
        });
        left = left.saturating_sub(take);
    }
    windows
}

pub(crate) fn initial_progress(
    members: &[MemberSpec],
    stored: Option<&StoredFrontier>,
) -> Vec<MemberProgress> {
    members
        .iter()
        .map(|spec| {
            stored
                .and_then(|stored| {
                    stored
                        .frontier
                        .members
                        .iter()
                        .find(|member| member.member == spec.member)
                })
                .map_or(MemberProgress::start(*spec), |member| {
                    MemberProgress::resume(*spec, *member)
                })
        })
        .collect()
}

#[doc = "Marks each scanned `(member, index)` as used and returns the stored frontier update for the members"]
#[doc = "whose trailing unused run shrank, or `None` when none did."]
#[doc = ""]
#[doc = "The update keeps the stored tip, coverage and stop reason, so a later sync resumes discovery from"]
#[doc = "the shortened run even when this one stops before extending it."]
pub(crate) fn reopen(
    members: &mut [MemberProgress],
    used: impl IntoIterator<Item = (u32, u32)>,
    stored: &StoredFrontier,
) -> Option<FrontierUpdate> {
    let mut reopened: Vec<FrontierMember> = Vec::new();
    for (member, index) in used {
        let Some(progress) = members
            .iter_mut()
            .find(|progress| progress.spec.member == member)
        else {
            continue;
        };
        if progress.mark_used(index) {
            reopened.retain(|entry| entry.member != member);
            reopened.push(progress.frontier());
        }
    }
    (!reopened.is_empty()).then_some(FrontierUpdate {
        members: reopened,
        tip: stored.frontier.tip,
        coverage: stored.frontier.coverage,
        stop_reason: stored.frontier.stop_reason,
    })
}

#[doc = "Coverage, stop reason and whether the scan ends after this round."]
pub(crate) fn verdict(
    members: &[MemberProgress],
    gapped: bool,
    max_scripts: u64,
    scanned: u64,
    interrupt: Option<StopReason>,
) -> (Coverage, StopReason, bool) {
    if members.iter().all(MemberProgress::is_done) {
        let reason = if gapped {
            StopReason::GapSatisfied
        } else {
            StopReason::Completed
        };
        return (Coverage::Complete, reason, true);
    }
    if scanned >= max_scripts {
        return (Coverage::Partial, StopReason::ScriptCap, true);
    }
    match interrupt {
        Some(reason) => (Coverage::Partial, reason, true),
        None => (Coverage::Partial, StopReason::Interrupted, false),
    }
}

#[doc = "Transactions a checkpoint gathers before it is committed, whatever its script count."]
pub(crate) const CHECKPOINT_TRANSACTIONS: usize = 10_000;

#[doc = "Whether the rounds gathered so far fill one checkpoint of `scripts_per_checkpoint` scripts."]
pub(crate) fn checkpoint_due(
    scripts: usize,
    transactions: usize,
    scripts_per_checkpoint: u32,
) -> bool {
    transactions >= CHECKPOINT_TRANSACTIONS
        || u32::try_from(scripts).map_or(true, |scripts| scripts >= scripts_per_checkpoint)
}

#[doc = "Whether one checkpoint of `scripts_per_checkpoint` scripts plus a round fits the archive's row bound."]
pub(crate) fn checkpoint_fits(
    scripts_per_round: u32,
    scripts_per_checkpoint: u32,
) -> Result<bool, std::num::TryFromIntError> {
    let rows = u64::from(scripts_per_round).saturating_add(u64::from(scripts_per_checkpoint));
    let bound = u64::try_from(clams_storage_sqlite::MAX_CHECKPOINT_ITEMS)?;
    Ok(scripts_per_checkpoint != 0 && rows <= bound)
}

#[doc = "Derives the scripts for each planned `window` in order."]
pub(crate) fn derive_windows(
    windows: &[Window],
    derive: &mut (impl FnMut(u32, u32, u32) -> Result<Vec<ScriptEntry>, DeriveError> + ?Sized),
) -> Result<Vec<(Window, Vec<ScriptEntry>)>, DeriveError> {
    windows
        .iter()
        .map(|window| Ok((*window, derive(window.member, window.start, window.end)?)))
        .collect()
}

#[doc = "Frontier update that advances a complete scan's tip without changing member progress."]
pub(crate) const fn tip_advance_frontier(tip: ChainTip, stored: &StoredFrontier) -> FrontierUpdate {
    FrontierUpdate {
        members: Vec::new(),
        tip: Some(tip),
        coverage: stored.frontier.coverage,
        stop_reason: stored.frontier.stop_reason,
    }
}
