#![doc = "`ChainArchiveStatus`: what a connection's chain archive holds, read offline after a sync."]

use clams_ledger::ConnectionId;
use clams_ledger::{Generation, Revision};
use clams_storage_sqlite::api::StorageError;
use clams_storage_sqlite::{ChainTip, Coverage, StopReason};

use crate::Engine;

#[doc = "What a connection's chain archive holds, read offline after a sync."]
#[non_exhaustive]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChainArchiveStatus {
    #[doc = "Current connection generation."]
    pub connection_generation: Generation,
    #[doc = "Current settings revision, when the connection is configured."]
    pub configuration_revision: Option<Revision>,
    #[doc = "Whether the scan covers the configured scope."]
    pub coverage: Coverage,
    #[doc = "Why the last scan stopped."]
    pub stop_reason: StopReason,
    #[doc = "Time the scan last reached a complete answer, in Unix seconds."]
    pub completed_at: Option<u64>,
    #[doc = "Chain tip the last sync observed."]
    pub tip: Option<ChainTip>,
    #[doc = "Watched scripts the connection stores."]
    pub watched_scripts: u64,
    #[doc = "Confirmed transactions attached to the connection."]
    pub transactions: u64,
    #[doc = "Number of checkpoints committed for the connection."]
    pub data_revision: u64,
}

impl Engine {
    #[doc = "Reads the chain archive status of an xpub, descriptor or Address connection."]
    #[doc = ""]
    #[doc = "Returns `None` when the connection does not exist or has not synced into the archive."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails when the archive or the connection cannot be read."]
    pub fn chain_archive_status(
        &self,
        connection_id: ConnectionId,
    ) -> Result<Option<ChainArchiveStatus>, StorageError> {
        let Some(stored) = self.store.load_scan_frontier(connection_id)? else {
            return Ok(None);
        };
        let Some(counts) = self.store.chain_archive_counts(connection_id)? else {
            return Ok(None);
        };
        let Some(descriptor) = self.read()?.connection_descriptor(connection_id)? else {
            return Ok(None);
        };
        Ok(Some(ChainArchiveStatus {
            connection_generation: descriptor.connection.generation,
            configuration_revision: descriptor.configuration.map(|record| record.revision),
            coverage: stored.frontier.coverage,
            stop_reason: stored.frontier.stop_reason,
            completed_at: stored.completed_at,
            tip: stored.frontier.tip,
            watched_scripts: counts.watched_scripts,
            transactions: counts.transactions,
            data_revision: counts.data_revision,
        }))
    }
}
