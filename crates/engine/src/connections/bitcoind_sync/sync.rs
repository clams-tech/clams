#![doc = "Bitcoin Core sync entry point and its per-sync limits."]

use clams_bitcoind::Client;
use clams_ledger::ConnectionId;
use clams_storage_sqlite::{ChainTip, Coverage, SqliteStorage, StopReason};

use super::{
    cursor::{SCANNED_STREAM, decode},
    error::BitcoindSyncError,
    rpc::Rpc,
    session::Session,
};
use crate::connections::chain_sync::{
    ChainPlan, ChainSyncKind, ChainSyncOutcome, MemberProgress, SyncStats, initial_progress,
};

#[doc = "Per-sync bounds."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct BitcoindSyncLimits {
    #[doc = "Scripts a discovery may scan before ending with partial coverage."]
    pub(crate) max_scripts: u64,
    #[doc = "Largest accepted ordinary response body in bytes; also bounds a `scanblocks` span."]
    pub(crate) max_response_bytes: usize,
}

#[doc = "Everything a sync needs to know about one connection."]
#[derive(Clone, Copy)]
pub(crate) struct BitcoindSyncSpec<'a> {
    #[doc = "Connection the archive rows belong to."]
    pub(crate) connection_id: ConnectionId,
    #[doc = "Network, members and script source of the connection."]
    pub(crate) plan: &'a ChainPlan,
    #[doc = "Per-sync bounds."]
    pub(crate) limits: BitcoindSyncLimits,
    #[doc = "Time stamped on a completed scan or refresh, in Unix seconds."]
    pub(crate) completed_at: u64,
    #[doc = "The root revision a full resync started at: scan from the beginning, restamp every row and keep the"]
    #[doc = "stored position until the scan completes; `None` resumes the stored scan."]
    pub(crate) full_resync: Option<clams_ledger::Revision>,
}

pub(super) fn outcome(
    kind: ChainSyncKind,
    verdict: (Coverage, StopReason, ChainTip),
    stats: SyncStats,
    stopped: Option<StopReason>,
) -> ChainSyncOutcome {
    let (coverage, stop_reason, tip) = verdict;
    ChainSyncOutcome {
        kind,
        coverage,
        stop_reason,
        tip,
        stats,
        stopped,
    }
}

#[doc = "Syncs one connection's confirmed history from Bitcoin Core into the chain archive."]
#[doc = ""]
#[doc = "An incomplete scan resumes its stored frontier with one `scanblocks` pass per round. A complete"]
#[doc = "scan is probed by the node's tip: unchanged costs one request, otherwise the blocks above the"]
#[doc = "stored position (or from the fork point when the node's hash there changed) are scanned and"]
#[doc = "the connection's rows at those heights are replaced; a newly used script in a gap-limited member's"]
#[doc = "trailing unused run resumes discovery past it. `stop` is polled between"]
#[doc = "spans and block batches; an early stop keeps every checkpoint already committed."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Fails on transport, decoding, derivation or storage errors. Every checkpoint committed before"]
#[doc = "the failure stays, so the next call resumes; a failed refresh commits nothing."]
pub(crate) fn sync_bitcoind(
    client: &Client,
    store: &mut SqliteStorage,
    spec: &BitcoindSyncSpec<'_>,
    mut stop: impl FnMut() -> Option<StopReason>,
) -> Result<ChainSyncOutcome, BitcoindSyncError> {
    let stored = if spec.full_resync.is_some() {
        None
    } else {
        store.load_scan_frontier(spec.connection_id)?
    };
    let scanned = match &stored {
        Some(stored) if stored.completed_at.is_some() => store
            .source_cursor(spec.connection_id, SCANNED_STREAM)?
            .map(|bytes| decode(&bytes))
            .transpose()?,
        Some(_) | None => None,
    };
    let mut session = Session {
        rpc: Rpc::new(client, spec.limits.max_response_bytes),
        store,
        connection: spec.connection_id,
        network: spec.plan.network,
        stats: SyncStats::default(),
        full: spec.full_resync,
    };
    let chain = session.rpc.chain()?;
    let mut members = initial_progress(&spec.plan.members, stored.as_ref());
    let (Some(stored), Some(scanned)) = (stored.as_ref(), scanned) else {
        return session.scan(spec, &mut stop, chain, members);
    };
    let probed = session.refresh(spec, &mut stop, chain, scanned, stored, &mut members)?;
    if probed.stopped.is_some() || members.iter().all(MemberProgress::is_done) {
        return Ok(probed);
    }
    session.scan(spec, &mut stop, chain, members)
}
