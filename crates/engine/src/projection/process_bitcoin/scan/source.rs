#![doc = r" One chain-archive connection read in height order, with its watched scripts as an ownership map."]

use super::{
    super::{Source, invalid},
    lnd::{self, LndRows},
    policy::PolicyIndex,
};
use crate::{
    Engine, ProjectionError,
    connections::{
        chain_archive::{ChainArchiveScope, asserted, row_txid},
        core_ln::archive::{native_archive, row_txid as native_row_txid},
    },
};
use bitcoin::{Network, Txid};
use clams_bitcoin::archive::{ArchiveEvidence, BitcoinArchiveRecord};
use clams_ledger::ConnectionId;
use clams_storage_sqlite::api::ConnectionKind;
use clams_storage_sqlite::{HistoryEntry, SqliteStorage};
use std::collections::{HashMap, VecDeque};

const PAGE_ROWS: usize = 500;

#[doc = r" How a source's archive rows turn into archive records."]
pub(super) enum Rows {
    #[doc = r" A wallet or Address chain archive: a transaction record and a confirmation per row."]
    Chain {
        scope: ChainArchiveScope,
        archive_id: String,
    },
    #[doc = r" A Core Lightning native-history archive: one native transaction record per row."]
    Native { source: String },
    #[doc = r" An LND archive: the records of each wallet row and of the transactions its channel rows name."]
    Lnd(LndRows),
}

impl Rows {
    #[doc = r" The transaction id text of the transaction record `evidence` names, when this source's archive wrote it."]
    pub(super) fn row_txid<'a>(&self, evidence: &'a ArchiveEvidence) -> Option<&'a str> {
        match self {
            Self::Chain { scope, archive_id } => row_txid(scope, archive_id, evidence),
            Self::Native { source } => native_row_txid(source, evidence),
            Self::Lnd(lnd) => lnd.row_txid(evidence),
        }
    }
}

pub(super) struct SourceScan<'a> {
    pub(super) rows: Rows,
    pub(super) connection_id: ConnectionId,
    pub(super) statement_history: bool,
    pub(super) network: Network,
    pub(super) owned: HashMap<Vec<u8>, Vec<(u32, u32)>>,
    pub(super) coverage: Option<BitcoinArchiveRecord>,
    pub(super) policy: PolicyIndex,
    pub(super) records: u64,
    pub(super) store: &'a SqliteStorage,
    page: VecDeque<HistoryEntry>,
    after: Option<(u32, Txid)>,
    exhausted: bool,
}

impl<'a> SourceScan<'a> {
    pub(super) fn open(
        engine: &'a Engine,
        source: &Source,
        ordinary_wallet: bool,
    ) -> Result<Self, ProjectionError> {
        let policy = match &source.policy {
            Some(policy) => crate::connections::bitcoin_policy::policy_records(
                source.connection_id,
                policy,
                ordinary_wallet && source.is_ordinary_wallet(),
            )
            .map_err(ProjectionError::invalid_because(
                "connection policy records could not be encoded",
            ))?,
            None => Vec::new(),
        };
        if let Some(node) = &source.lnd {
            return lnd::open(engine, source.connection_id, node);
        }
        if source.kind == ConnectionKind::CoreLn {
            let archive = native_archive(engine, source.connection_id)?;
            let mut records = archive.facts;
            records.extend(policy);
            return Self::native(
                &engine.store,
                (source.connection_id, archive.network, archive.source),
                PolicyIndex::new(records)?,
            );
        }
        let scope = super::super::archive::chain_scope(engine, source.connection_id, source.kind)?;
        let coverage = ordinary_wallet.then(|| scope.channel_coverage());
        Self::new(&engine.store, scope, coverage, PolicyIndex::new(policy)?)
    }

    #[doc = r" Opens the Core Lightning archive of `connection` with its facts and policy already indexed."]
    fn native(
        store: &'a SqliteStorage,
        (connection_id, network, source): (ConnectionId, Network, String),
        policy: PolicyIndex,
    ) -> Result<Self, ProjectionError> {
        let records = u64::try_from(policy.len()).map_err(ProjectionError::invalid_because(
            "policy record count exceeds u64",
        ))?;
        Ok(Self {
            rows: Rows::Native { source },
            connection_id,
            statement_history: false,
            network,
            owned: HashMap::new(),
            coverage: None,
            policy,
            records,
            store,
            page: VecDeque::new(),
            after: None,
            exhausted: false,
        })
    }

    #[doc = r" Opens the archive of an LND connection with its channel-index `coverage` and its channel"]
    #[doc = r" rows indexed as policy; `rows` is how many there were."]
    pub(super) fn lnd(
        store: &'a SqliteStorage,
        (connection_id, network): (ConnectionId, Network),
        lnd: LndRows,
        coverage: BitcoinArchiveRecord,
        (policy, rows): (PolicyIndex, u64),
    ) -> Result<Self, ProjectionError> {
        let records = rows
            .checked_add(1)
            .ok_or(invalid("LND native source count overflow"))?;
        Ok(Self {
            rows: Rows::Lnd(lnd),
            connection_id,
            statement_history: false,
            network,
            owned: HashMap::new(),
            coverage: Some(coverage),
            policy,
            records,
            store,
            page: VecDeque::new(),
            after: None,
            exhausted: false,
        })
    }

    #[doc = r" Opens the archive of `scope` with its already-built policy index."]
    pub(super) fn new(
        store: &'a SqliteStorage,
        scope: ChainArchiveScope,
        coverage: Option<BitcoinArchiveRecord>,
        policy: PolicyIndex,
    ) -> Result<Self, ProjectionError> {
        let archive_id = scope.archive_id();
        let (owned, ownership_records) = watched_map(store, &scope)?;
        let policy_records = u64::try_from(policy.len()).map_err(
            ProjectionError::invalid_because("policy record count exceeds u64"),
        )?;
        let records = 1_u64
            .checked_add(ownership_records)
            .and_then(|count| count.checked_add(u64::from(coverage.is_some())))
            .and_then(|count| count.checked_add(policy_records))
            .ok_or(invalid("Bitcoin record count overflow"))?;
        Ok(Self {
            connection_id: scope.connection_id,
            statement_history: store
                .statement_history_exists(scope.connection_id)
                .map_err(ProjectionError::SourceStorage)?,
            network: scope.network,
            rows: Rows::Chain { scope, archive_id },
            owned,
            coverage,
            policy,
            records,
            store,
            page: VecDeque::new(),
            after: None,
            exhausted: false,
        })
    }

    #[doc = r" The height of the next unread history row."]
    pub(super) fn head_height(&mut self) -> Result<Option<u32>, ProjectionError> {
        while self.page.is_empty() && !self.exhausted {
            let page = self
                .store
                .chain_history_page(self.connection_id, self.network, self.after, PAGE_ROWS)
                .map_err(ProjectionError::SourceStorage)?;
            match page.last() {
                Some(last) => self.after = Some((last.height, last.txid)),
                None => self.exhausted = true,
            }
            self.page = page
                .into_iter()
                .filter(|entry| self.retains(&entry.txid))
                .collect();
        }
        Ok(self.page.front().map(|entry| entry.height))
    }

    #[doc = r" Whether the scan reads `txid` from this archive: every row, except that an LND archive keeps"]
    #[doc = r" only its node wallet rows and the transactions its channel rows name."]
    fn retains(&self, txid: &Txid) -> bool {
        match &self.rows {
            Rows::Lnd(lnd) => lnd.retains(txid),
            Rows::Chain { .. } | Rows::Native { .. } => true,
        }
    }

    #[doc = r" The archive row of `txid`, read by key, or `None` when the connection does not hold it."]
    pub(super) fn lookup(&self, txid: Txid) -> Result<Option<HistoryEntry>, ProjectionError> {
        if !self.retains(&txid) {
            return Ok(None);
        }
        self.store
            .connection_chain_transaction(self.connection_id, self.network, txid)
            .map_err(ProjectionError::SourceStorage)
    }

    #[doc = r" Removes and returns every unread row confirmed at `height`."]
    pub(super) fn take_height(
        &mut self,
        height: u32,
    ) -> Result<Vec<HistoryEntry>, ProjectionError> {
        let mut taken = Vec::new();
        while self.head_height()? == Some(height) {
            if let Some(entry) = self.page.pop_front() {
                taken.push(entry);
            }
        }
        let rows = u64::try_from(taken.len()).map_err(ProjectionError::invalid_because(
            "archive row count exceeds u64",
        ))?;
        self.add_rows(rows)?;
        Ok(taken)
    }

    fn add_rows(&mut self, rows: u64) -> Result<(), ProjectionError> {
        let per_row = match self.rows {
            Rows::Chain { .. } => 2,
            Rows::Native { .. } => 1,
            Rows::Lnd(_) => 0,
        };
        self.records = rows
            .checked_mul(per_row)
            .and_then(|count| self.records.checked_add(count))
            .ok_or(invalid("Bitcoin record count overflow"))?;
        Ok(())
    }

    #[doc = r" Counts every history row of the archive as read, for a scan that loads transactions by key."]
    pub(super) fn count_rows(&mut self) -> Result<(), ProjectionError> {
        let counts = self
            .store
            .chain_archive_counts(self.connection_id)
            .map_err(ProjectionError::SourceStorage)?;
        self.add_rows(counts.map_or(0, |counts| counts.transactions))
    }

    #[doc = r" Whether the archive is a Lightning node's: its channel facts can claim transactions."]
    pub(super) const fn is_node(&self) -> bool {
        matches!(self.rows, Rows::Native { .. } | Rows::Lnd(_))
    }

    #[doc = r" The transactions a node archive holds or names: its history rows, its policy facts and its LND channel rows."]
    pub(super) fn node_transactions(
        &self,
    ) -> Result<std::collections::BTreeSet<Txid>, ProjectionError> {
        let mut found = self.policy.named();
        if let Rows::Lnd(lnd) = &self.rows {
            found.extend(lnd.lifecycle());
        }
        let mut after = None;
        loop {
            let page = self
                .store
                .connection_transactions_page(self.connection_id, after, PAGE_ROWS)
                .map_err(ProjectionError::SourceStorage)?;
            let Some(last) = page.last() else {
                return Ok(found);
            };
            after = Some(last.txid);
            found.extend(
                page.iter()
                    .map(|row| row.txid)
                    .filter(|id| self.retains(id)),
            );
        }
    }

    #[doc = r" The transactions the archive's policy and channel rows name that it may not hold."]
    pub(super) fn named_transactions(&self) -> std::collections::BTreeMap<String, Txid> {
        let mut named = std::collections::BTreeMap::new();
        if let Rows::Lnd(lnd) = &self.rows {
            named.extend(lnd.lifecycle().map(|txid| (txid.to_string(), txid)));
        }
        named.extend(
            self.policy
                .targets()
                .chain(self.policy.wallet_spenders())
                .map(|txid| (txid.to_string(), txid)),
        );
        named
    }
}

type OwnedScripts = HashMap<Vec<u8>, Vec<(u32, u32)>>;

fn watched_map(
    store: &SqliteStorage,
    scope: &ChainArchiveScope,
) -> Result<(OwnedScripts, u64), ProjectionError> {
    let mut owned = OwnedScripts::new();
    let mut count = 0_u64;
    let mut after = None;
    loop {
        let page = store
            .watched_scripts_page(scope.connection_id, after, PAGE_ROWS)
            .map_err(ProjectionError::SourceStorage)?;
        let Some(last) = page.last() else {
            return Ok((owned, count));
        };
        after = Some((last.member, last.index));
        for script in page
            .iter()
            .filter(|script| asserted(scope.ownership, script))
        {
            owned
                .entry(script.script.clone())
                .or_default()
                .push((script.member, script.index));
            count = count
                .checked_add(1)
                .ok_or(invalid("Bitcoin record count overflow"))?;
        }
    }
}
