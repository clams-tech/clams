#![doc = "Esplora sync entry point and its per-sync limits."]

use bitcoin::Network;
use clams_esplora::Client;
use clams_ledger::ConnectionId;
use clams_storage_sqlite::{ChainTip, Coverage, SqliteStorage, StopReason};

use super::{
    error::EsploraSyncError,
    refresh::Refreshed,
    rpc::{Rpc, coordinates},
    session::Session,
};
use crate::connections::chain_sync::{
    ChainSyncKind, ChainSyncOutcome, DeriveError, MemberProgress, MemberSpec, ScriptEntry,
    SyncStats, TipRelation, chain_tip, checkpoint_fits, has_rows_above_tip, initial_progress,
    observe_tip_relation,
};

#[doc = "Per-sync bounds."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EsploraSyncLimits {
    #[doc = "Scripts queried per round."]
    pub scripts_per_round: u32,
    #[doc = "Scripts a discovery gathers before it commits one checkpoint; rounds accumulate until then."]
    pub scripts_per_checkpoint: u32,
    #[doc = "Scripts a discovery may query before ending with partial coverage."]
    pub max_scripts: u64,
    #[doc = "Largest accepted response body in bytes."]
    pub max_response_bytes: usize,
    #[doc = "Requests in flight at once."]
    pub in_flight: usize,
}

impl EsploraSyncLimits {
    #[doc = "Builds per-sync bounds for an Esplora archive sync."]
    #[must_use]
    pub const fn new(
        scripts_per_round: u32,
        scripts_per_checkpoint: u32,
        max_scripts: u64,
        max_response_bytes: usize,
        in_flight: usize,
    ) -> Self {
        Self {
            scripts_per_round,
            scripts_per_checkpoint,
            max_scripts,
            max_response_bytes,
            in_flight,
        }
    }
}

#[doc = "Everything a sync needs to know about one connection."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug)]
pub struct EsploraSyncSpec<'a> {
    #[doc = "Connection the archive rows belong to."]
    pub connection_id: ConnectionId,
    #[doc = "Network of the connection's scripts."]
    pub network: Network,
    #[doc = "Members to scan on an initial or resumed discovery."]
    pub members: &'a [MemberSpec],
    #[doc = "Per-sync bounds."]
    pub limits: EsploraSyncLimits,
    #[doc = "Time stamped on a completed scan or refresh, in Unix seconds."]
    pub completed_at: u64,
    #[doc = "The root revision a full resync started at: scan from the beginning, restamp every row and keep the"]
    #[doc = "stored position until the scan completes; `None` resumes the stored scan."]
    pub full_resync: Option<clams_ledger::Revision>,
}

impl<'a> EsploraSyncSpec<'a> {
    #[doc = "Builds a resuming Esplora archive sync specification."]
    #[must_use]
    pub const fn new(
        connection_id: ConnectionId,
        network: Network,
        members: &'a [MemberSpec],
        limits: EsploraSyncLimits,
        completed_at: u64,
    ) -> Self {
        Self {
            connection_id,
            network,
            members,
            limits,
            completed_at,
            full_resync: None,
        }
    }

    #[doc = "Configures an optional full-resync root revision."]
    #[must_use]
    pub const fn with_full_resync(mut self, full_resync: Option<clams_ledger::Revision>) -> Self {
        self.full_resync = full_resync;
        self
    }
}

pub(super) fn finished(
    kind: ChainSyncKind,
    coverage: Coverage,
    stop_reason: StopReason,
    tip: ChainTip,
    stats: SyncStats,
) -> ChainSyncOutcome {
    let outcome = ChainSyncOutcome::new(kind, coverage, stop_reason, tip, stats);
    if coverage == Coverage::Partial {
        outcome.stopped_by(stop_reason)
    } else {
        outcome
    }
}

fn validate(spec: &EsploraSyncSpec<'_>) -> Result<(), EsploraSyncError> {
    if spec.limits.scripts_per_round == 0
        || spec.limits.in_flight == 0
        || !checkpoint_fits(
            spec.limits.scripts_per_round,
            spec.limits.scripts_per_checkpoint,
        )?
    {
        return Err(EsploraSyncError::InvalidLimits);
    }
    Ok(())
}

impl Session<'_> {
    #[doc = "Reads the tip and relates it to the stored one with the fewest requests."]
    #[doc = ""]
    #[doc = "An unchanged tip hash costs one request; otherwise the height and the hash at that height follow,"]
    #[doc = "plus the provider's hash at the stored height when the tip moved forward."]
    fn observe_tip(
        &self,
        stored: Option<ChainTip>,
    ) -> Result<(clams_storage_sqlite::ChainHeader, TipRelation), EsploraSyncError> {
        let Some(old) = stored else {
            return Ok((self.rpc.tip()?, TipRelation::Advanced));
        };
        if has_rows_above_tip(self.store, self.connection, Some(old))? {
            return Ok((self.rpc.tip()?, TipRelation::Reorged));
        }
        if self.rpc.tip_hash()? == old.hash {
            return Ok((coordinates(old.height, old.hash), TipRelation::Unchanged));
        }
        let current = self.rpc.tip()?;
        let (relation, _) =
            observe_tip_relation(self.store, self.connection, Some(old), &current, |height| {
                Ok::<_, EsploraSyncError>(Some(coordinates(height, self.rpc.hash_at(height)?)))
            })?;
        Ok((current, relation))
    }
}

#[doc = "Syncs one connection's confirmed history through a single Esplora client."]
#[doc = ""]
#[doc = "An incomplete scan resumes its stored frontier. A complete scan whose tip hash is unchanged costs one"]
#[doc = "request: only confirmed history is synced, so it cannot have changed. Otherwise each script's confirmed"]
#[doc = "transaction count is probed; only changed scripts are paged, newest first, back to their stored newest"]
#[doc = "transaction. A stored tip that left the best chain, a fallen count or a vanished stored transaction"]
#[doc = "triggers one rescan of every watched script. A script newly used in a gap-limited member's trailing"]
#[doc = "unused run resumes discovery past it. `derive` returns the scripts of `(member, start, end)`"]
#[doc = "and is called only for discovery. `stop` is polled between rounds and chunks; an early stop keeps"]
#[doc = "every checkpoint already committed."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Fails on transport, decoding, derivation or storage errors. Every checkpoint committed before"]
#[doc = "the failure stays, so the next call resumes; a failed rescan keeps the old tip, so the next call rescans."]
pub fn sync_esplora(
    client: &Client,
    store: &mut SqliteStorage,
    spec: &EsploraSyncSpec<'_>,
    mut derive: impl FnMut(u32, u32, u32) -> Result<Vec<ScriptEntry>, DeriveError>,
    mut stop: impl FnMut() -> Option<StopReason>,
) -> Result<ChainSyncOutcome, EsploraSyncError> {
    validate(spec)?;
    let stored = if spec.full_resync.is_some() {
        None
    } else {
        store.load_scan_frontier(spec.connection_id)?
    };
    let mut session = Session {
        rpc: Rpc::new(
            client,
            spec.limits.max_response_bytes,
            spec.limits.in_flight,
        ),
        store,
        connection: spec.connection_id,
        network: spec.network,
        stats: SyncStats::default(),
        full: spec.full_resync,
    };
    let mut members = initial_progress(spec.members, stored.as_ref());
    let Some(complete) = stored
        .as_ref()
        .filter(|stored| stored.completed_at.is_some())
    else {
        let tip = session.rpc.tip()?;
        return session.scan(spec, &mut derive, &mut stop, &tip, members);
    };
    let (tip, relation) = session.observe_tip(complete.frontier.tip)?;
    let probed = match relation {
        TipRelation::Unchanged => finished(
            ChainSyncKind::Refresh,
            complete.frontier.coverage,
            complete.frontier.stop_reason,
            chain_tip(&tip),
            session.stats,
        ),
        TipRelation::Advanced => {
            match session.refresh(spec, &mut stop, &tip, complete, &mut members)? {
                Refreshed::Done(outcome) => outcome,
                Refreshed::Rescan => {
                    session.reorg(spec, &mut stop, &tip, complete, &mut members)?
                }
            }
        }
        TipRelation::Reorged => session.reorg(spec, &mut stop, &tip, complete, &mut members)?,
    };
    if probed.stopped.is_some() || members.iter().all(MemberProgress::is_done) {
        return Ok(probed);
    }
    session.scan(spec, &mut derive, &mut stop, &tip, members)
}
