#![doc = "Probes a complete Liquid scan against stored scripts and provider tip, fetching history only for changed scripts and advancing gap-limited frontiers when needed."]

use std::collections::BTreeMap;

use clams_storage_sqlite::api::catalogue::{LiquidDescriptorMember, WalletDiscoveryPolicy};
use clams_storage_sqlite::{
    FrontierMember, LiquidHeader, MAX_PAGE_ROWS, StopReason, StoredFrontier, WatchedScript,
};

use super::{
    discover::{Discovered, MemberCursor},
    error::LiquidSyncError,
    fold::{Confirmed, LiquidScript},
    provider::Provider,
    session::Session,
    sync::LiquidSyncSpec,
    tip::chain_tip,
};
use crate::connections::chain_sync::{ChainSyncKind, ChainSyncOutcome};

type StoredScripts = BTreeMap<(u32, u32), WatchedScript>;

impl Session<'_> {
    pub(super) fn stored_scripts(&self) -> Result<StoredScripts, LiquidSyncError> {
        let mut stored = StoredScripts::new();
        let mut after = None;
        loop {
            let page =
                self.store
                    .liquid_watched_scripts_page(self.connection, after, MAX_PAGE_ROWS)?;
            let Some(last) = page.last() else {
                return Ok(stored);
            };
            after = Some((last.member, last.index));
            stored.extend(
                page.into_iter()
                    .map(|script| ((script.member, script.index), script)),
            );
        }
    }

    #[doc = "Esplora only: a complete scan whose stored tip hash is the provider's current tip hash."]
    #[doc = ""]
    #[doc = "Confirmed history cannot change without a new block, so one request settles the probe."]
    pub(super) fn unchanged_tip(
        &mut self,
        spec: &LiquidSyncSpec<'_>,
        stored: &StoredFrontier,
    ) -> Result<Option<ChainSyncOutcome>, LiquidSyncError> {
        let (Provider::Esplora(rpc), Some(tip)) = (&self.rpc, stored.frontier.tip) else {
            return Ok(None);
        };
        if rpc.tip_hash()? != tip.hash || !self.covers(spec, stored)? {
            return Ok(None);
        }
        Ok(Some(ChainSyncOutcome {
            kind: ChainSyncKind::Refresh,
            coverage: stored.frontier.coverage,
            stop_reason: stored.frontier.stop_reason,
            tip,
            stats: self.stats,
            stopped: None,
        }))
    }

    pub(super) fn covers(
        &self,
        spec: &LiquidSyncSpec<'_>,
        stored: &StoredFrontier,
    ) -> Result<bool, LiquidSyncError> {
        let scripts = self.stored_scripts()?;
        covers_settings(spec, stored, &scripts)
    }

    #[doc = "Probes a complete scan: subscribe every watched script, re-history only changed ones,"]
    #[doc = "and extend gap-limited members if tail addresses became used."]
    pub(super) fn refresh(
        &mut self,
        spec: &LiquidSyncSpec<'_>,
        stop: &mut impl FnMut() -> Option<StopReason>,
        tip: &LiquidHeader,
        stored: &StoredFrontier,
    ) -> Result<Option<ChainSyncOutcome>, LiquidSyncError> {
        let scripts = self.stored_scripts()?;
        if !covers_settings(spec, stored, &scripts)? {
            return Ok(None);
        }
        if let Some(reason) = stop() {
            return Ok(Some(self.stopped(ChainSyncKind::Refresh, tip, reason)));
        }
        self.scripts = scripts
            .values()
            .map(|known| LiquidScript {
                member: known.member,
                index: known.index,
                script: known.script.clone(),
            })
            .collect();
        let all: Vec<&LiquidScript> = self.scripts.iter().collect();
        let statuses = self.rpc.statuses(&all)?;
        self.stats.scripts_queried = self
            .stats
            .scripts_queried
            .saturating_add(u64::try_from(all.len())?);
        let mut status_map: BTreeMap<(u32, u32), Option<Vec<u8>>> = BTreeMap::new();
        let mut changed_indices: Vec<usize> = Vec::new();
        for (pos, (script, status)) in self.scripts.iter().zip(statuses).enumerate() {
            let changed = scripts
                .get(&(script.member, script.index))
                .is_none_or(|known| self.rpc.changed(known.status.as_deref(), status.as_deref()));
            if changed {
                changed_indices.push(pos);
            }
            status_map.insert((script.member, script.index), status);
        }
        let member_gaps = compute_member_gaps(spec, &status_map)?;
        let needs_extension = member_gaps.iter().any(|(_, need_more)| *need_more);
        if changed_indices.is_empty() && !needs_extension {
            return Ok(Some(ChainSyncOutcome {
                kind: ChainSyncKind::Refresh,
                coverage: stored.frontier.coverage,
                stop_reason: StopReason::Completed,
                tip: chain_tip(tip),
                stats: self.stats,
                stopped: None,
            }));
        }
        let mut discovered = Discovered {
            confirmed: Confirmed::new(),
            watched: Vec::new(),
            frontier: Vec::new(),
        };
        if !changed_indices.is_empty() {
            let query: Vec<&LiquidScript> = changed_indices
                .iter()
                .filter_map(|&pos| self.scripts.get(pos))
                .collect();
            let histories = self.rpc.histories(&query)?;
            self.stats.scripts_queried = self
                .stats
                .scripts_queried
                .saturating_add(u64::try_from(query.len())?);
            for (script, history) in query.iter().zip(histories) {
                discovered.confirmed.extend(history.confirmed);
                self.coords.extend(
                    history
                        .coords
                        .into_iter()
                        .map(|header| (header.height, header)),
                );
                discovered.watched.push(script.watched(history.status));
            }
        }
        for (ordinal, (frontier, need_more)) in member_gaps.into_iter().enumerate() {
            let Some(member) = spec.settings.members.get(ordinal) else {
                continue;
            };
            if need_more {
                let cursor = MemberCursor {
                    ordinal: frontier.member,
                    member,
                    start_index: frontier.next_index,
                    unused_gap: frontier.unused_gap,
                };
                match self.discover_member(cursor, stop, &mut discovered)? {
                    Ok(updated) => discovered.frontier.push(updated),
                    Err(reason) => {
                        return Ok(Some(self.stopped(ChainSyncKind::Refresh, tip, reason)));
                    }
                }
            } else {
                discovered.frontier.push(frontier);
            }
        }
        self.commit_discovered(spec, stop, tip, discovered, ChainSyncKind::Refresh)
            .map(Some)
    }
}

fn covers_settings(
    spec: &LiquidSyncSpec<'_>,
    stored: &StoredFrontier,
    scripts: &StoredScripts,
) -> Result<bool, LiquidSyncError> {
    if !spec.scripts.is_empty()
        && spec
            .settings
            .members
            .iter()
            .all(|member| member.policy == WalletDiscoveryPolicy::Finite)
    {
        return Ok(spec.scripts.iter().all(|script| {
            scripts
                .get(&(script.member, script.index))
                .is_some_and(|known| known.script == script.script)
        }));
    }
    let frontier_by_member: BTreeMap<u32, &FrontierMember> = stored
        .frontier
        .members
        .iter()
        .map(|member| (member.member, member))
        .collect();
    for (ordinal, member) in spec.settings.members.iter().enumerate() {
        let member_id = u32::try_from(ordinal)?;
        let Some(frontier) = frontier_by_member.get(&member_id) else {
            return Ok(false);
        };
        if !member_scripts_match(member_id, member, frontier, scripts)? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn member_scripts_match(
    member_id: u32,
    member: &LiquidDescriptorMember,
    frontier: &FrontierMember,
    scripts: &StoredScripts,
) -> Result<bool, LiquidSyncError> {
    match member.policy {
        WalletDiscoveryPolicy::Finite => {
            if frontier.next_index < member.end_exclusive {
                return Ok(false);
            }
            for (index, script) in member.derive_range(member.start, member.end_exclusive)? {
                if scripts
                    .get(&(member_id, index))
                    .is_none_or(|known| known.script != script.as_bytes())
                {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        WalletDiscoveryPolicy::GapLimited { gap_limit } => {
            if frontier.next_index < member.start {
                return Ok(false);
            }
            if frontier.next_index < member.end_exclusive && frontier.unused_gap < gap_limit {
                return Ok(false);
            }
            let sample = member.derive_range(member.start, member.start.saturating_add(1))?;
            Ok(sample.into_iter().all(|(index, script)| {
                scripts
                    .get(&(member_id, index))
                    .is_some_and(|known| known.script == script.as_bytes())
            }))
        }
        _ => Ok(false),
    }
}

fn compute_member_gaps(
    spec: &LiquidSyncSpec<'_>,
    statuses: &BTreeMap<(u32, u32), Option<Vec<u8>>>,
) -> Result<Vec<(FrontierMember, bool)>, LiquidSyncError> {
    let mut results = Vec::with_capacity(spec.settings.members.len());
    for (ordinal, member) in spec.settings.members.iter().enumerate() {
        let member_id = u32::try_from(ordinal)?;
        let mut next_index = member.start;
        let mut unused_gap = 0_u32;
        for (&(m, idx), status) in statuses.range((member_id, 0)..=(member_id, u32::MAX)) {
            if m != member_id {
                continue;
            }
            next_index = next_index.max(idx.saturating_add(1));
            unused_gap = if status.is_some() {
                0
            } else {
                unused_gap.saturating_add(1)
            };
        }
        let need_more = match member.policy {
            WalletDiscoveryPolicy::GapLimited { gap_limit } => {
                next_index < member.end_exclusive && unused_gap < gap_limit
            }
            WalletDiscoveryPolicy::Finite | _ => next_index < member.end_exclusive,
        };
        results.push((
            FrontierMember {
                member: member_id,
                next_index,
                unused_gap,
            },
            need_more,
        ));
    }
    Ok(results)
}
