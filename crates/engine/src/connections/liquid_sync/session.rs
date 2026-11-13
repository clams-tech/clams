#![doc = "One Liquid Electrum sync command: the socket, the archive and the connection it feeds."]

use std::collections::{BTreeMap, BTreeSet};

use bitcoin::Txid;
use clams_ledger::ConnectionId;
use clams_storage_sqlite::{
    LiquidCheckpoint, LiquidHeader, LiquidTransaction, MAX_CHECKPOINT_ITEMS, SqliteStorage,
};

use super::{
    error::LiquidSyncError,
    fold::{Confirmed, parent_txids},
    provider::Provider,
};
use crate::connections::chain_sync::SyncStats;

#[doc = "One Liquid Electrum command: the socket, the archive and the connection it feeds."]
pub(super) struct Session<'a> {
    pub(super) rpc: Provider<'a>,
    pub(super) coords: BTreeMap<u32, LiquidHeader>,
    pub(super) store: &'a mut SqliteStorage,
    pub(super) connection: ConnectionId,
    pub(super) network: String,
    #[doc = "The network's L-BTC, carried by the first checkpoint this first sync commits."]
    pub(super) policy_asset: Option<clams_storage_sqlite::api::catalogue::AssetDefinition>,
    pub(super) stats: SyncStats,
    pub(super) scripts: &'a [super::fold::LiquidScript],
    pub(super) viewing: &'a [clams_liquid_wallet::Slip77Descriptor],
    #[doc = "The root revision a full resync started at; `None` resumes the stored scan."]
    pub(super) full: Option<clams_ledger::Revision>,
}

#[doc = "Facts one batch of confirmed pairs needs stored."]
pub(super) struct Gathered {
    pub(super) transactions: Vec<LiquidTransaction>,
    pub(super) headers: Vec<LiquidHeader>,
    pub(super) opened: Vec<clams_storage_sqlite::LiquidOpenedOutput>,
}

impl Session<'_> {
    pub(super) fn checkpoint(&self) -> LiquidCheckpoint {
        LiquidCheckpoint::new(self.connection, self.network.clone())
    }

    #[doc = "Commits one checkpoint; during a full resync only the one that completes the scan stores its position."]
    #[doc = "The first checkpoint of a first sync also registers the network's L-BTC."]
    pub(super) fn commit(
        &mut self,
        checkpoint: &mut LiquidCheckpoint,
    ) -> Result<(), LiquidSyncError> {
        checkpoint.full_pass = crate::connections::chain_sync::stage(
            &mut crate::connections::chain_sync::ScanPosition {
                frontier: &mut checkpoint.frontier,
                cursors: &mut checkpoint.cursors,
                completion: checkpoint.completion,
            },
            self.full,
        );
        checkpoint.policy_asset.clone_from(&self.policy_asset);
        self.store.write_liquid_checkpoint(checkpoint)?;
        self.policy_asset = None;
        self.stats.commits = self.stats.commits.saturating_add(1);
        Ok(())
    }

    fn unknown_txids(&self, txids: &[Txid]) -> Result<Vec<Txid>, LiquidSyncError> {
        let mut unknown = Vec::new();
        for chunk in txids.chunks(MAX_CHECKPOINT_ITEMS) {
            let known = self.store.known_liquid_transactions(&self.network, chunk)?;
            unknown.extend(chunk.iter().copied().filter(|txid| !known.contains(txid)));
        }
        Ok(unknown)
    }

    fn unknown_heights(&self, heights: &BTreeSet<u32>) -> Result<Vec<u32>, LiquidSyncError> {
        let all: Vec<u32> = heights.iter().copied().collect();
        let mut unknown = Vec::new();
        for chunk in all.chunks(MAX_CHECKPOINT_ITEMS) {
            let known = self.store.known_liquid_heights(&self.network, chunk)?;
            unknown.extend(
                chunk
                    .iter()
                    .copied()
                    .filter(|height| !known.contains(height)),
            );
        }
        Ok(unknown)
    }

    #[doc = "Fetches each unknown transaction, each unknown input parent and each unknown height once."]
    #[doc = ""]
    #[doc = "`all_heights` refetches every height, used after a reorg replaced stored headers."]
    pub(super) fn gather(
        &mut self,
        batch: &[(Txid, u32)],
        tip: &LiquidHeader,
        all_heights: bool,
    ) -> Result<Gathered, LiquidSyncError> {
        let txids: Vec<Txid> = batch.iter().map(|(txid, _)| *txid).collect();
        let wanted = self.unknown_txids(&txids)?;
        let mut fetched = self.rpc.transactions(&wanted)?;
        let mut parents = BTreeSet::new();
        for (_, bytes) in &fetched {
            parents.extend(parent_txids(bytes)?);
        }
        let parents: Vec<Txid> = parents
            .into_iter()
            .filter(|parent| !txids.contains(parent))
            .collect();
        let parents = self.unknown_txids(&parents)?;
        fetched.extend(self.rpc.transactions(&parents)?);
        let distinct: BTreeSet<u32> = batch.iter().map(|(_, height)| *height).collect();
        let heights = if all_heights {
            distinct.iter().copied().collect()
        } else {
            self.unknown_heights(&distinct)?
        };
        let (headers, fetched_headers) = self.rpc.headers(&heights, &self.coords, tip)?;
        self.stats.transactions_fetched = self
            .stats
            .transactions_fetched
            .saturating_add(u64::try_from(fetched.len())?);
        self.stats.headers_fetched = self
            .stats
            .headers_fetched
            .saturating_add(u64::try_from(fetched_headers)?);
        let opened = self.open_batch(&txids, &fetched)?;
        Ok(Gathered {
            opened,
            transactions: fetched
                .into_iter()
                .map(|(txid, bytes)| LiquidTransaction { txid, bytes })
                .collect(),
            headers,
        })
    }

    #[doc = "Connection transactions in the archive that the rescanned `confirmed` set no longer lists."]
    pub(super) fn vanished(&self, confirmed: &Confirmed) -> Result<Vec<Txid>, LiquidSyncError> {
        let mut removed = BTreeSet::new();
        let mut after: Option<Txid> = None;
        loop {
            let page = self.store.connection_transactions_page(
                self.connection,
                after,
                clams_storage_sqlite::MAX_PAGE_ROWS,
            )?;
            let Some(last) = page.last() else {
                break;
            };
            after = Some(last.txid);
            removed.extend(
                page.iter()
                    .map(|row| row.txid)
                    .filter(|txid| !confirmed.contains_key(txid)),
            );
        }
        Ok(removed.into_iter().collect())
    }
}
