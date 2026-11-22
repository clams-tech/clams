#![doc = r" Loading one confirmed block of archive rows from every source and ordering it parent-first."]

use super::{Archived, Scan, invalid, source::Rows};
use crate::{
    ProjectionError,
    connections::{chain_archive::transaction_records, core_ln::archive::native_transaction},
};
use bitcoin::{Transaction, Txid, consensus::deserialize, hashes::Hash as _};
use clams_bitcoin::archive::BitcoinArchiveRecord;
use clams_storage_sqlite::HistoryEntry;
use std::collections::{BTreeMap, HashMap};

#[doc = r" The height of a block and the archive rows of it, each with the position of the source that holds it."]
pub(super) type TakenBlock = (u32, Vec<(usize, HistoryEntry)>);

impl Scan<'_> {
    #[doc = r" Reads the lowest unread height from every source, or the lowest selected block; false when none remain."]
    pub(super) fn load_block(&mut self) -> Result<bool, ProjectionError> {
        let Some((height, taken)) = (if self.selection.is_some() {
            self.take_selected()?
        } else {
            self.take_lowest()?
        }) else {
            return Ok(false);
        };
        let mut block = BTreeMap::<[u8; 32], Txid>::new();
        let mut imported = BTreeMap::<usize, Vec<Txid>>::new();
        for (position, entry) in taken {
            if self
                .sources
                .get(position)
                .is_some_and(|source| source.statement_history)
            {
                imported.entry(position).or_default().push(entry.txid);
            }
            let (decoded, rows) = self.decode_row(position, &entry)?;
            block.insert(entry.txid.to_byte_array(), entry.txid);
            self.retained
                .entry(entry.txid)
                .or_insert_with(|| Archived {
                    transaction: decoded,
                    statement_inputs: Vec::new(),
                    height,
                    records: Vec::new(),
                })
                .records
                .push((position, rows));
        }
        for (position, ids) in imported {
            let source = self
                .sources
                .get(position)
                .ok_or(invalid("scan source index is out of range"))?;
            for statement in source
                .store
                .statement_bitcoin_transactions(source.connection_id, &ids)
                .map_err(ProjectionError::SourceStorage)?
            {
                let archived = self.retained.get_mut(&statement.txid).ok_or(invalid(
                    "statement inputs name a transaction outside the selected block",
                ))?;
                archived.statement_inputs.push((position, statement.inputs));
            }
        }
        self.queue = self.parent_first(block.into_values())?.into();
        Ok(true)
    }

    fn take_lowest(&mut self) -> Result<Option<TakenBlock>, ProjectionError> {
        let mut lowest = None;
        for source in &mut self.sources {
            if let Some(height) = source.head_height()? {
                lowest = Some(lowest.map_or(height, |current: u32| current.min(height)));
            }
        }
        let Some(height) = lowest else {
            return Ok(None);
        };
        let mut taken = Vec::new();
        for (position, source) in self.sources.iter_mut().enumerate() {
            for entry in source.take_height(height)? {
                taken.push((position, entry));
            }
        }
        Ok(Some((height, taken)))
    }

    #[doc = r" Decodes one archive row of the source at `position` into its transaction and archive records."]
    pub(super) fn decode_row(
        &self,
        position: usize,
        entry: &HistoryEntry,
    ) -> Result<(Transaction, Vec<BitcoinArchiveRecord>), ProjectionError> {
        let Some(source) = self.sources.get(position) else {
            return Err(invalid("scan source index is out of range"));
        };
        let rows = match &source.rows {
            Rows::Chain { scope, archive_id } => {
                let (transaction, confirmation) = transaction_records(scope, archive_id, entry)
                    .map_err(ProjectionError::invalid_because(
                        "archived transaction has no stored header",
                    ))?;
                vec![transaction, confirmation]
            }
            Rows::Native { source } => vec![native_transaction(source, entry)?],
            Rows::Lnd(lnd) => lnd.records(source.store, source.network, entry)?,
        };
        let decoded: Transaction =
            deserialize(&entry.bytes).map_err(ProjectionError::invalid_because(
                "archived transaction bytes do not decode; resync the connection",
            ))?;
        Ok((decoded, rows))
    }

    fn parent_first(&self, ids: impl Iterator<Item = Txid>) -> Result<Vec<Txid>, ProjectionError> {
        let ids = ids.collect::<Vec<_>>();
        let positions: HashMap<_, _> = ids.iter().copied().zip(0..).collect();
        let mut dependencies = Vec::with_capacity(ids.len());
        for child in &ids {
            let archived = self
                .retained
                .get(child)
                .ok_or_else(|| invalid("archived block lost a transaction"))?;
            dependencies.push(
                archived
                    .transaction
                    .input
                    .iter()
                    .filter(|input| input.previous_output.txid != *child)
                    .filter_map(|input| positions.get(&input.previous_output.txid).copied())
                    .collect(),
            );
        }
        clams_bitcoin::parent_first(&dependencies)
            .ok_or_else(|| invalid("archived block transactions spend each other in a cycle"))?
            .into_iter()
            .map(|index| {
                ids.get(index)
                    .copied()
                    .ok_or_else(|| invalid("archived block lost a transaction"))
            })
            .collect()
    }
}
