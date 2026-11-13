#![doc = "One Electrum sync command: the socket, the archive and the connection it feeds."]

use std::collections::BTreeSet;

use bitcoin::Network;
use clams_ledger::ConnectionId;
use clams_storage_sqlite::{
    ChainCheckpoint, ChainHeader, ChainTransaction, ConnectionTransaction, SqliteStorage,
    WatchedScript,
};

use super::{
    error::ElectrumSyncError,
    fold::Confirmed,
    known::{unknown_heights, unknown_txids},
    rpc::Rpc,
};
use crate::connections::chain_sync::SyncStats;

#[doc = "Confirmed pairs and changed watched scripts gathered since the last checkpoint."]
#[derive(Default)]
pub(super) struct Pending {
    pub(super) confirmed: Confirmed,
    pub(super) watched: Vec<WatchedScript>,
}

#[doc = "Facts a round fetched for its confirmed pairs."]
pub(super) struct Gathered {
    pub(super) transactions: Vec<ChainTransaction>,
    pub(super) headers: Vec<ChainHeader>,
}

#[doc = "One Electrum command: the socket, the archive and the connection it feeds."]
pub(super) struct Session<'a> {
    pub(super) rpc: Rpc<'a>,
    pub(super) store: &'a mut SqliteStorage,
    pub(super) connection: ConnectionId,
    pub(super) network: Network,
    pub(super) stats: SyncStats,
    #[doc = "The root revision a full resync started at; `None` resumes the stored scan."]
    pub(super) full: Option<clams_ledger::Revision>,
}

impl Session<'_> {
    #[doc = "Fetches each unknown txid and each unknown height once for `confirmed`."]
    #[doc = ""]
    #[doc = "Heights at or above `deferred_from` are left for the caller, which replaces them after a reorg."]
    pub(super) fn gather(
        &mut self,
        confirmed: &Confirmed,
        tip: &ChainHeader,
        deferred_from: Option<u32>,
    ) -> Result<Gathered, ElectrumSyncError> {
        let txids = unknown_txids(self.store, self.network, confirmed)?;
        let transactions = self.rpc.transactions(&txids)?;
        let distinct: BTreeSet<u32> = confirmed
            .values()
            .copied()
            .filter(|height| deferred_from.is_none_or(|from| *height < from))
            .collect();
        let wanted = unknown_heights(self.store, self.network, &distinct)?;
        let headers = self.headers_at(wanted, tip)?;
        self.stats.transactions_fetched = self
            .stats
            .transactions_fetched
            .saturating_add(u64::try_from(transactions.len())?);
        Ok(Gathered {
            transactions,
            headers,
        })
    }

    #[doc = "Fetches the header at each of `heights`, taking the subscribed tip's from `tip`."]
    pub(super) fn headers_at(
        &mut self,
        heights: Vec<u32>,
        tip: &ChainHeader,
    ) -> Result<Vec<ChainHeader>, ElectrumSyncError> {
        let (from_tip, to_fetch): (Vec<u32>, Vec<u32>) = heights
            .into_iter()
            .partition(|height| *height == tip.height);
        let mut headers = self.rpc.headers(&to_fetch)?;
        if !from_tip.is_empty() {
            headers.push(tip.clone());
        }
        self.stats.headers_fetched = self
            .stats
            .headers_fetched
            .saturating_add(u64::try_from(to_fetch.len())?);
        Ok(headers)
    }

    pub(super) fn checkpoint(&self) -> ChainCheckpoint {
        ChainCheckpoint::new(self.connection, self.network)
    }

    pub(super) fn attach(
        checkpoint: &mut ChainCheckpoint,
        gathered: Gathered,
        confirmed: &Confirmed,
    ) {
        checkpoint.transactions = gathered.transactions;
        checkpoint.headers = gathered.headers;
        checkpoint.connection_transactions = confirmed
            .iter()
            .map(|(txid, height)| ConnectionTransaction {
                txid: *txid,
                height: *height,
            })
            .collect();
    }

    #[doc = "Commits one checkpoint; during a full resync only the one that completes the scan stores its position."]
    pub(super) fn commit(
        &mut self,
        checkpoint: &mut ChainCheckpoint,
    ) -> Result<(), ElectrumSyncError> {
        checkpoint.full_pass = crate::connections::chain_sync::stage(
            &mut crate::connections::chain_sync::ScanPosition {
                frontier: &mut checkpoint.frontier,
                cursors: &mut checkpoint.cursors,
                completion: checkpoint.completion,
            },
            self.full,
        );
        self.store.write_chain_checkpoint(checkpoint)?;
        self.stats.commits = self.stats.commits.saturating_add(1);
        Ok(())
    }
}
