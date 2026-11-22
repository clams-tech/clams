#![doc = r" Height-ordered scan of chain-archive connections into per-transaction archive groups."]

mod block;
mod closure;
mod group;
mod keyed;
mod lnd;
mod policy;
mod references;
mod source;

use super::{Source, invalid};
use crate::{Engine, ProjectionError, projection::process_bitcoin::EvidenceGroup};
use bitcoin::{Transaction, Txid};
use clams_bitcoin::archive::{BitcoinArchiveRecord, BitcoinArchiveScope};
use source::SourceScan;
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

#[doc = r" One scanned transaction: its identity and the archive group of its records and archived parents."]
pub(super) struct ArchivedTransaction {
    pub(super) txid: String,
    pub(super) group: EvidenceGroup,
}

#[doc = r" One archived transaction with the archive records every source holds for it."]
struct Archived {
    transaction: Transaction,
    statement_inputs: Vec<(usize, Vec<clams_journal::statement::StatementBitcoinInput>)>,
    height: u32,
    records: Vec<(usize, Vec<BitcoinArchiveRecord>)>,
}

#[doc = r" The scan over every source of one Bitcoin network group."]
#[doc = r""]
#[doc = r" Memory scales with one block plus the parents it reloads, never with total history."]
pub(super) struct Scan<'a> {
    sources: Vec<SourceScan<'a>>,
    scope: BitcoinArchiveScope,
    retained: HashMap<Txid, Archived>,
    queue: VecDeque<Txid>,
    #[doc = r" The blocks of the transactions an incremental scan reads by key, lowest height first; `None` reads every row."]
    selection: Option<BTreeMap<u32, BTreeSet<Txid>>>,
}

impl<'a> Scan<'a> {
    #[doc = r" Opens every source of the group under the combined archive `scope`."]
    pub(super) fn open(
        engine: &'a Engine,
        group: &[Source],
        scope: BitcoinArchiveScope,
        ordinary_wallet: bool,
    ) -> Result<Self, ProjectionError> {
        let sources = group
            .iter()
            .map(|source| SourceScan::open(engine, source, ordinary_wallet))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self::new(sources, scope))
    }

    #[doc = r" A scan over already-opened `sources` under the combined archive `scope`."]
    fn new(sources: Vec<SourceScan<'a>>, scope: BitcoinArchiveScope) -> Self {
        Self {
            sources,
            scope,
            retained: HashMap::new(),
            queue: VecDeque::new(),
            selection: None,
        }
    }

    #[doc = r" Records read from each source so far, in the order the sources were opened."]
    pub(super) fn source_records(&self) -> Vec<u64> {
        self.sources.iter().map(|source| source.records).collect()
    }

    #[doc = r" The records every source holds once all its archive rows are counted as read."]
    pub(super) fn count_records(&mut self) -> Result<Vec<u64>, ProjectionError> {
        for source in &mut self.sources {
            source.count_rows()?;
        }
        Ok(self.source_records())
    }

    pub(super) fn held(&self, txid: Txid) -> Result<bool, ProjectionError> {
        for source in &self.sources {
            if source.lookup(txid)?.is_some() {
                return Ok(true);
            }
        }
        Ok(false)
    }

    #[doc = r" The next transaction's group, or `None` once every source is exhausted."]
    pub(super) fn next_group(&mut self) -> Result<Option<ArchivedTransaction>, ProjectionError> {
        while self.queue.is_empty() {
            if !self.load_block()? {
                return Ok(None);
            }
        }
        let Some(txid) = self.queue.pop_front() else {
            return Err(invalid("archived transaction queue lost its head"));
        };
        self.reload_parents(txid)?;
        self.reload_references(txid)?;
        let built = self.build(txid)?;
        if self.queue.is_empty() {
            self.retained.clear();
        }
        Ok(Some(built))
    }
}
