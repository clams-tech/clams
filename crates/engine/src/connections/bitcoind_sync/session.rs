#![doc = "One Bitcoin Core sync command: the client, the archive and the connection it feeds."]

use bitcoin::Network;
use clams_ledger::ConnectionId;
use clams_storage_sqlite::{ChainCheckpoint, SqliteStorage};

use super::{error::BitcoindSyncError, rpc::Rpc};
use crate::connections::chain_sync::SyncStats;

#[doc = "One Bitcoin Core command: the client, the archive and the connection it feeds."]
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
    pub(super) fn checkpoint(&self) -> ChainCheckpoint {
        ChainCheckpoint::new(self.connection, self.network)
    }

    #[doc = "Commits one checkpoint; during a full resync only the one that completes the scan stores its position."]
    pub(super) fn commit(
        &mut self,
        checkpoint: &mut ChainCheckpoint,
    ) -> Result<(), BitcoindSyncError> {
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
