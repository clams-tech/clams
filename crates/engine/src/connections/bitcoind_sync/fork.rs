#![doc = "Chooses where a Bitcoin Core refresh scans again: above the stored tip or from the fork point."]

use clams_storage_sqlite::ChainTip;

use super::{
    error::BitcoindSyncError,
    rpc::{Chain, hash_bytes},
    session::Session,
};
use crate::connections::chain_sync::{ChainSyncKind, fork_start};

impl Session<'_> {
    #[doc = "Chooses the first height to scan again and whether the node's chain changed."]
    #[doc = ""]
    #[doc = "The node's hash at the stored height is compared with the hash the same node gave us before."]
    pub(super) fn restart_height(
        &self,
        scanned: ChainTip,
        chain: Chain,
    ) -> Result<(ChainSyncKind, u32), BitcoindSyncError> {
        let unchanged = scanned.height <= chain.tip.height
            && self
                .rpc
                .hashes_at(&[scanned.height])?
                .first()
                .is_some_and(|hash| hash_bytes(*hash) == scanned.hash);
        if unchanged {
            return Ok((ChainSyncKind::Refresh, scanned.height.saturating_add(1)));
        }
        Ok((
            ChainSyncKind::Reorg,
            fork_start(
                self.store,
                self.network,
                scanned.height.min(chain.tip.height),
                |heights| {
                    Ok::<_, BitcoindSyncError>(
                        self.rpc
                            .hashes_at(heights)?
                            .into_iter()
                            .map(hash_bytes)
                            .collect(),
                    )
                },
            )?,
        ))
    }
}
