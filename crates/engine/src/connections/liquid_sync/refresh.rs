#![doc = "Probes a complete Liquid scan against the stored scripts and provider tip, fetching history again only for scripts whose status changed."]

use std::collections::BTreeMap;

use clams_storage_sqlite::{
    LiquidHeader, MAX_PAGE_ROWS, StopReason, StoredFrontier, WatchedScript,
};

use super::{
    error::LiquidSyncError, fold::LiquidScript, provider::Provider, session::Session,
    sync::LiquidSyncSpec, tip::chain_tip,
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
        if rpc.tip_hash()? != tip.hash || !self.covers(spec)? {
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

    pub(super) fn covers(&self, spec: &LiquidSyncSpec<'_>) -> Result<bool, LiquidSyncError> {
        let scripts = self.stored_scripts()?;
        Ok(spec.scripts.iter().all(|script| {
            scripts
                .get(&(script.member, script.index))
                .is_some_and(|known| known.script == script.script)
        }))
    }

    #[doc = "Probes a complete scan: subscribe every script, re-history only the changed ones."]
    #[doc = ""]
    #[doc = "A probe that finds nothing changed commits nothing, so the connection's `data_revision`, which"]
    #[doc = "journal processing keys on, advances only when archived facts change."]
    #[doc = ""]
    #[doc = "Returns `None` when the stored scan does not cover exactly the configured scripts."]
    pub(super) fn refresh(
        &mut self,
        spec: &LiquidSyncSpec<'_>,
        stop: &mut impl FnMut() -> Option<StopReason>,
        tip: &LiquidHeader,
        stored: &StoredFrontier,
    ) -> Result<Option<ChainSyncOutcome>, LiquidSyncError> {
        let scripts = self.stored_scripts()?;
        let covered = spec.scripts.iter().all(|script| {
            scripts
                .get(&(script.member, script.index))
                .is_some_and(|known| known.script == script.script)
        });
        if !covered {
            return Ok(None);
        }
        if let Some(reason) = stop() {
            return Ok(Some(self.stopped(ChainSyncKind::Refresh, tip, reason)));
        }
        let all: Vec<&LiquidScript> = spec.scripts.iter().collect();
        let statuses = self.rpc.statuses(&all)?;
        self.stats.scripts_queried = self
            .stats
            .scripts_queried
            .saturating_add(u64::try_from(all.len())?);
        let changed: Vec<&LiquidScript> = spec
            .scripts
            .iter()
            .zip(&statuses)
            .filter(|(script, status)| {
                scripts
                    .get(&(script.member, script.index))
                    .is_none_or(|known| {
                        self.rpc.changed(known.status.as_deref(), status.as_deref())
                    })
            })
            .map(|(script, _)| script)
            .collect();
        if !changed.is_empty() {
            return self
                .catch_up(spec, stop, tip, &changed, ChainSyncKind::Refresh)
                .map(Some);
        }
        Ok(Some(ChainSyncOutcome {
            kind: ChainSyncKind::Refresh,
            coverage: stored.frontier.coverage,
            stop_reason: stored.frontier.stop_reason,
            tip: chain_tip(tip),
            stats: self.stats,
            stopped: None,
        }))
    }
}
