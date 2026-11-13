#![doc = "One Esplora sync command: the client, the archive and the connection it feeds."]

use bitcoin::Network;
use clams_ledger::ConnectionId;
use clams_storage_sqlite::{
    ChainCheckpoint, ChainTransaction, MAX_CHECKPOINT_ITEMS, SqliteStorage,
};

use super::{error::EsploraSyncError, fold::Harvest, rpc::Rpc};
use crate::connections::chain_sync::SyncStats;

#[doc = "One Esplora command: the client, the archive and the connection it feeds."]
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
    fn unknown(&self, harvest: &Harvest) -> Result<Vec<bitcoin::Txid>, EsploraSyncError> {
        let wanted: Vec<bitcoin::Txid> = harvest.confirmed.keys().copied().collect();
        let mut unknown = Vec::new();
        for chunk in wanted.chunks(MAX_CHECKPOINT_ITEMS) {
            let stored = self.store.known_chain_transactions(self.network, chunk)?;
            unknown.extend(chunk.iter().filter(|txid| !stored.contains(*txid)).copied());
        }
        Ok(unknown)
    }

    #[doc = "Fetches each transaction of `harvest` the archive lacks, once, and returns the checkpoint carrying"]
    #[doc = "them with the harvest's headers, prevouts and connection rows."]
    pub(super) fn checkpoint(
        &mut self,
        harvest: &Harvest,
    ) -> Result<ChainCheckpoint, EsploraSyncError> {
        harvest.check_bounds()?;
        let fetched: Vec<ChainTransaction> = self.rpc.transactions(&self.unknown(harvest)?)?;
        self.stats.transactions_fetched = self
            .stats
            .transactions_fetched
            .saturating_add(u64::try_from(fetched.len())?);
        let mut checkpoint = ChainCheckpoint::new(self.connection, self.network);
        checkpoint.transactions = fetched;
        checkpoint.headers = harvest.headers();
        checkpoint.prevouts = harvest.prevouts();
        checkpoint.connection_transactions = harvest.connection_transactions();
        Ok(checkpoint)
    }

    pub(super) fn queried(&mut self, scripts: usize) -> Result<(), EsploraSyncError> {
        self.stats.scripts_queried = self
            .stats
            .scripts_queried
            .saturating_add(u64::try_from(scripts)?);
        Ok(())
    }

    #[doc = "Commits one checkpoint; during a full resync only the one that completes the scan stores its position."]
    pub(super) fn commit(
        &mut self,
        checkpoint: &mut ChainCheckpoint,
    ) -> Result<(), EsploraSyncError> {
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
