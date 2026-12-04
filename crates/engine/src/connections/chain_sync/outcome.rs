#![doc = "Counters a chain sync reports for measurement."]

use clams_storage_sqlite::{ChainTip, Coverage, StopReason, StoredFrontier};

#[doc = "Counters a sync reports for measurement."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct SyncStats {
    #[doc = "Checkpoints committed."]
    pub commits: u32,
    #[doc = "Scripts whose history or status was requested."]
    pub scripts_queried: u64,
    #[doc = "Transactions fetched from the provider."]
    pub transactions_fetched: u64,
    #[doc = "Block headers fetched from the provider, excluding the tip subscription."]
    pub headers_fetched: u64,
}

#[doc = "Which path a sync took."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ChainSyncKind {
    #[doc = "Initial or resumed discovery."]
    Scan,
    #[doc = "Probe of a complete scan."]
    Refresh,
    #[doc = "Rescan after the stored tip left the best chain."]
    Reorg,
}

#[doc = "Result of one chain-archive sync command."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ChainSyncOutcome {
    #[doc = "Path taken."]
    pub kind: ChainSyncKind,
    #[doc = "Coverage the archive now reports."]
    pub coverage: Coverage,
    #[doc = "Why the scan stopped."]
    pub stop_reason: StopReason,
    #[doc = "Tip observed by this command."]
    pub tip: ChainTip,
    #[doc = "Work counters."]
    pub stats: SyncStats,
    #[doc = "The caller's stop request that ended this command early, if any."]
    pub stopped: Option<StopReason>,
}

impl ChainSyncOutcome {
    #[doc = "Starts an outcome that no caller stop request ended early."]
    #[must_use]
    pub const fn new(
        kind: ChainSyncKind,
        coverage: Coverage,
        stop_reason: StopReason,
        tip: ChainTip,
        stats: SyncStats,
    ) -> Self {
        Self {
            kind,
            coverage,
            stop_reason,
            tip,
            stats,
            stopped: None,
        }
    }

    #[doc = "Marks the outcome as ended early by the caller's stop request."]
    #[must_use]
    pub const fn stopped_by(mut self, reason: StopReason) -> Self {
        self.stopped = Some(reason);
        self
    }

    #[doc = "Builds a completed or partial outcome, marking `stopped` when `coverage` is partial."]
    #[must_use]
    pub const fn finished(
        kind: ChainSyncKind,
        coverage: Coverage,
        stop_reason: StopReason,
        tip: ChainTip,
        stats: SyncStats,
    ) -> Self {
        let outcome = Self::new(kind, coverage, stop_reason, tip, stats);
        if matches!(coverage, Coverage::Partial) {
            outcome.stopped_by(stop_reason)
        } else {
            outcome
        }
    }

    #[doc = "Builds an outcome for a refresh or reorg stopped early by the caller."]
    #[must_use]
    pub const fn refresh_early(
        kind: ChainSyncKind,
        stored: &StoredFrontier,
        tip: ChainTip,
        stats: SyncStats,
        reason: StopReason,
    ) -> Self {
        Self::finished(
            kind,
            stored.frontier.coverage,
            stored.frontier.stop_reason,
            tip,
            stats,
        )
        .stopped_by(reason)
    }
}
