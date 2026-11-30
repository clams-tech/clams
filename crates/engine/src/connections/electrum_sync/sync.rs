#![doc = "Electrum sync entry point and its per-sync limits."]

use bitcoin::Network;
use clams_electrum::{Client, MAX_BATCH_REQUESTS};
use clams_ledger::ConnectionId;
use clams_storage_sqlite::{SqliteStorage, StopReason};

use super::{error::ElectrumSyncError, rpc::Rpc, session::Session};
use crate::connections::chain_sync::{
    ChainSyncKind, ChainSyncOutcome, DeriveError, MemberProgress, MemberSpec, ScriptEntry,
    SyncStats, TipRelation, chain_tip, checkpoint_fits, has_rows_above_tip, initial_progress,
    needs_stored_header, relate,
};

#[doc = "Per-sync bounds."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ElectrumSyncLimits {
    #[doc = "Scripts queried per round, from one to the pipeline maximum."]
    pub scripts_per_round: u32,
    #[doc = "Scripts a discovery gathers before it commits one checkpoint; rounds accumulate until then."]
    pub scripts_per_checkpoint: u32,
    #[doc = "Scripts a discovery may query before ending with partial coverage."]
    pub max_scripts: u64,
    #[doc = "Largest accepted response body in bytes."]
    pub max_response_bytes: usize,
}

#[doc = "Everything a sync needs to know about one connection."]
#[derive(Clone, Copy, Debug)]
pub struct ElectrumSyncSpec<'a> {
    #[doc = "Connection the archive rows belong to."]
    pub connection_id: ConnectionId,
    #[doc = "Network of the connection's scripts."]
    pub network: Network,
    #[doc = "Members to scan on an initial or resumed discovery."]
    pub members: &'a [MemberSpec],
    #[doc = "Per-sync bounds."]
    pub limits: ElectrumSyncLimits,
    #[doc = "Time stamped on a completed scan or refresh, in Unix seconds."]
    pub completed_at: u64,
    #[doc = "The root revision a full resync started at: scan from the beginning, restamp every row and keep the"]
    #[doc = "stored position until the scan completes; `None` resumes the stored scan."]
    pub full_resync: Option<clams_ledger::Revision>,
}

fn validate(spec: &ElectrumSyncSpec<'_>) -> Result<(), ElectrumSyncError> {
    let rounds = usize::try_from(spec.limits.scripts_per_round)?;
    if rounds == 0
        || rounds > MAX_BATCH_REQUESTS
        || !checkpoint_fits(
            spec.limits.scripts_per_round,
            spec.limits.scripts_per_checkpoint,
        )?
    {
        return Err(ElectrumSyncError::InvalidLimits);
    }
    Ok(())
}

#[doc = "Syncs one connection's confirmed history through a single Electrum session."]
#[doc = ""]
#[doc = "The tip is subscribed once. An incomplete scan resumes its stored frontier. A complete scan"]
#[doc = "whose tip is unchanged costs that one request: only confirmed history is synced, so it cannot"]
#[doc = "have changed. Otherwise it is probed by script status, and a stored tip that left the best chain"]
#[doc = "triggers one rescan. When"]
#[doc = "the probe finds a script in a gap-limited member's trailing unused run newly used, discovery"]
#[doc = "resumes past it until the gap limit is met again."]
#[doc = "`derive` returns the scripts of `(member, start, end)` and is called only for discovery."]
#[doc = "`stop` is polled between rounds and chunks and returns `Interrupted` for cancellation or"]
#[doc = "`WallTimeCap` for a deadline; an early stop keeps every checkpoint already committed."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Fails on transport, decoding, derivation or storage errors. Every checkpoint committed before"]
#[doc = "the failure stays, so the next call resumes; a failed rescan keeps the old tip, so the next call rescans."]
pub fn sync_electrum(
    client: &Client,
    store: &mut SqliteStorage,
    spec: &ElectrumSyncSpec<'_>,
    mut derive: impl FnMut(u32, u32, u32) -> Result<Vec<ScriptEntry>, DeriveError>,
    mut stop: impl FnMut() -> Option<StopReason>,
) -> Result<ChainSyncOutcome, ElectrumSyncError> {
    validate(spec)?;
    let stored = if spec.full_resync.is_some() {
        None
    } else {
        store.load_scan_frontier(spec.connection_id)?
    };
    let mut session = Session {
        rpc: Rpc::new(client, spec.limits.max_response_bytes),
        store,
        connection: spec.connection_id,
        network: spec.network,
        stats: SyncStats::default(),
        full: spec.full_resync,
    };
    let tip = session.rpc.tip()?;
    let mut members = initial_progress(spec.members, stored.as_ref());
    let Some(complete) = stored
        .as_ref()
        .filter(|stored| stored.completed_at.is_some())
    else {
        return session.scan(spec, &mut derive, &mut stop, &tip, members);
    };
    let relation = if has_rows_above_tip(session.store, session.connection, complete.frontier.tip)?
    {
        TipRelation::Reorged
    } else {
        match complete.frontier.tip {
            Some(old) if needs_stored_header(old, &tip) => {
                let at_stored = session.rpc.headers(&[old.height])?;
                session.stats.headers_fetched = session.stats.headers_fetched.saturating_add(1);
                relate(old, &tip, at_stored.first())
            }
            Some(old) => relate(old, &tip, None),
            None => TipRelation::Advanced,
        }
    };
    let probed = match relation {
        TipRelation::Unchanged => ChainSyncOutcome::new(
            ChainSyncKind::Refresh,
            complete.frontier.coverage,
            complete.frontier.stop_reason,
            chain_tip(&tip),
            session.stats,
        ),
        TipRelation::Advanced => session.refresh(spec, &mut stop, &tip, complete, &mut members)?,
        TipRelation::Reorged => session.reorg(spec, &mut stop, &tip, complete, &mut members)?,
    };
    if probed.stopped.is_some() || members.iter().all(MemberProgress::is_done) {
        return Ok(probed);
    }
    session.scan(spec, &mut derive, &mut stop, &tip, members)
}
