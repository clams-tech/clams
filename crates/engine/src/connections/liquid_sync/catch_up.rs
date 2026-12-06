#![doc = "Catches up a Liquid archive by fetching and committing confirmed transactions in batches."]

use std::collections::BTreeMap;

use clams_storage_sqlite::{
    ConnectionTransaction, Coverage, FrontierMember, FrontierUpdate, LiquidHeader,
    MAX_CHECKPOINT_ITEMS, ScanCompletion, StopReason,
};

use super::{
    discover::Discovered,
    error::LiquidSyncError,
    fold::{Confirmed, LiquidScript},
    session::Session,
    sync::LiquidSyncSpec,
    tip::chain_tip,
};
use crate::connections::chain_sync::{ChainSyncKind, ChainSyncOutcome};

#[doc = "Confirmed transactions fetched and committed together in one checkpoint."]
const BATCH: usize = clams_electrum::MAX_BATCH_REQUESTS;

fn members(scripts: &[LiquidScript]) -> Vec<FrontierMember> {
    let mut ends = BTreeMap::new();
    for script in scripts {
        let next = ends.entry(script.member).or_insert(0_u32);
        *next = (*next).max(script.index.saturating_add(1));
    }
    ends.into_iter()
        .map(|(member, next_index)| FrontierMember {
            member,
            next_index,
            unused_gap: 0,
        })
        .collect()
}

impl Session<'_> {
    #[doc = "Queries the histories of `query`, then fetches and commits what they list in batches."]
    #[doc = ""]
    #[doc = "Every batch is one checkpoint; the last carries the script statuses, the complete frontier"]
    #[doc = "and the completion marker. A reorg commits everything in one all-or-nothing checkpoint."]
    pub(super) fn catch_up(
        &mut self,
        spec: &LiquidSyncSpec<'_>,
        stop: &mut impl FnMut() -> Option<StopReason>,
        tip: &LiquidHeader,
        query: &[&LiquidScript],
        kind: ChainSyncKind,
    ) -> Result<ChainSyncOutcome, LiquidSyncError> {
        let histories = self.rpc.histories(query)?;
        self.stats.scripts_queried = self
            .stats
            .scripts_queried
            .saturating_add(u64::try_from(query.len())?);
        let mut confirmed = Confirmed::new();
        let mut watched = Vec::with_capacity(query.len());
        for (script, history) in query.iter().zip(histories) {
            confirmed.extend(history.confirmed);
            self.coords.extend(
                history
                    .coords
                    .into_iter()
                    .map(|header| (header.height, header)),
            );
            watched.push(script.watched(history.status));
        }
        let frontier = members(&self.scripts);
        self.commit_discovered(
            spec,
            stop,
            tip,
            Discovered {
                confirmed,
                watched,
                frontier,
            },
            kind,
        )
    }

    pub(super) fn commit_discovered(
        &mut self,
        spec: &LiquidSyncSpec<'_>,
        stop: &mut impl FnMut() -> Option<StopReason>,
        tip: &LiquidHeader,
        mut discovered: Discovered,
        kind: ChainSyncKind,
    ) -> Result<ChainSyncOutcome, LiquidSyncError> {
        let reorg = kind == ChainSyncKind::Reorg;
        if reorg && discovered.confirmed.len() > MAX_CHECKPOINT_ITEMS {
            return Err(LiquidSyncError::LimitExceeded {
                resource: "reorg rescan transactions",
                limit: MAX_CHECKPOINT_ITEMS,
                actual: discovered.confirmed.len(),
            });
        }
        let removed = if reorg {
            self.vanished(&discovered.confirmed)?
        } else {
            Vec::new()
        };
        let mut pairs: Vec<_> = discovered.confirmed.into_iter().collect();
        pairs.sort_by_key(|(txid, height)| (*height, *txid));
        let mut batches: Vec<&[_]> = if reorg {
            vec![pairs.as_slice()]
        } else {
            pairs.chunks(BATCH).collect()
        };
        if batches.is_empty() {
            batches.push(&[]);
        }
        let last = batches.len().saturating_sub(1);
        for (position, batch) in batches.into_iter().enumerate() {
            if let Some(reason) = stop() {
                return Ok(self.stopped(kind, tip, reason));
            }
            let gathered = self.gather(batch, tip, reorg)?;
            let mut checkpoint = self.checkpoint();
            checkpoint.transactions = gathered.transactions;
            checkpoint.opened_outputs = gathered.opened;
            checkpoint.headers = gathered.headers;
            checkpoint.connection_transactions = batch
                .iter()
                .map(|(txid, height)| ConnectionTransaction {
                    txid: *txid,
                    height: *height,
                })
                .collect();
            if position == last {
                checkpoint.watched_scripts = std::mem::take(&mut discovered.watched);
                checkpoint.removed_transactions.clone_from(&removed);
                checkpoint.frontier = Some(FrontierUpdate {
                    members: std::mem::take(&mut discovered.frontier),
                    tip: Some(chain_tip(tip)),
                    coverage: Coverage::Complete,
                    stop_reason: StopReason::Completed,
                });
                checkpoint.completion = Some(ScanCompletion {
                    completed_at: spec.completed_at,
                });
            } else {
                checkpoint.frontier = Some(FrontierUpdate {
                    members: Vec::new(),
                    tip: Some(chain_tip(tip)),
                    coverage: Coverage::Partial,
                    stop_reason: StopReason::Interrupted,
                });
            }
            self.commit(&mut checkpoint)?;
        }
        Ok(ChainSyncOutcome {
            kind,
            coverage: Coverage::Complete,
            stop_reason: StopReason::Completed,
            tip: chain_tip(tip),
            stats: self.stats,
            stopped: None,
        })
    }

    pub(super) fn stopped(
        &self,
        kind: ChainSyncKind,
        tip: &LiquidHeader,
        reason: StopReason,
    ) -> ChainSyncOutcome {
        ChainSyncOutcome {
            kind,
            coverage: Coverage::Partial,
            stop_reason: reason,
            tip: chain_tip(tip),
            stats: self.stats,
            stopped: Some(reason),
        }
    }
}
