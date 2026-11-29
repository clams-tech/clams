#![doc = r" An LND connection read as a scan source: its wallet rows as archive rows and its channel rows as policy."]

use super::{
    super::{LndSource, lnd::WalletFacts},
    policy::PolicyIndex,
    source::SourceScan,
};
use crate::{Engine, ProjectionError, projection::lnd_bitcoin_archive::LndWalletArchiveLimits};
use bitcoin::{Network, Txid};
use clams_bitcoin::archive::ArchiveEvidence;
use clams_ledger::ConnectionId;
use clams_storage_sqlite::{HistoryEntry, SqliteStorage};

#[doc = r" The wallet facts, evidence sources and limits that turn one LND archive row into archive records."]
pub(super) struct LndRows {
    facts: WalletFacts,
    wallet_source: String,
    provider_source: String,
    limits: LndWalletArchiveLimits,
}

impl LndRows {
    #[doc = r" Whether the scan reads `txid`: a node wallet row or a transaction a channel row names."]
    pub(super) fn retains(&self, txid: &Txid) -> bool {
        self.facts.retains(txid)
    }

    #[doc = r" The transaction id text of the transaction record `evidence` names, when this archive wrote it."]
    pub(super) fn row_txid<'a>(&self, evidence: &'a ArchiveEvidence) -> Option<&'a str> {
        WalletFacts::row_txid(&self.wallet_source, evidence)
    }

    #[doc = r" The transactions the channel rows name for the journals, held by the archive or not."]
    pub(super) fn lifecycle(&self) -> impl Iterator<Item = Txid> {
        self.facts.lifecycle().iter().copied()
    }

    #[doc = r" The archive records of one archive row."]
    pub(super) fn records(
        &self,
        store: &SqliteStorage,
        network: Network,
        entry: &HistoryEntry,
    ) -> Result<Vec<clams_bitcoin::archive::BitcoinArchiveRecord>, ProjectionError> {
        self.facts.records(
            store,
            (network, &self.wallet_source, &self.provider_source),
            self.limits,
            entry,
        )
    }
}

#[doc = r" Opens the archive of an LND `connection`, its channel rows already indexed as policy."]
pub(super) fn open<'a>(
    engine: &'a Engine,
    connection_id: ConnectionId,
    lnd: &LndSource,
) -> Result<SourceScan<'a>, ProjectionError> {
    let facts = WalletFacts::load(
        &engine.store,
        connection_id,
        lnd.limits.native.max_payload_bytes,
    )?;
    let (channels, rows) = super::super::lnd::channel_records(engine, connection_id, lnd)?;
    SourceScan::lnd(
        &engine.store,
        (connection_id, lnd.archive.binding.network()),
        LndRows {
            facts,
            wallet_source: lnd.wallet_source.clone(),
            provider_source: lnd.provider_source.clone(),
            limits: lnd.limits,
        },
        super::super::lnd::channel_coverage(lnd),
        (PolicyIndex::new(channels)?, rows),
    )
}
