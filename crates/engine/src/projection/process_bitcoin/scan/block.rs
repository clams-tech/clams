#![doc = r" Loading one confirmed block of archive rows from every source and ordering it parent-first."]

use super::{Archived, Scan, invalid, source::Rows};
use crate::{
    ProjectionError,
    connections::{chain_archive::transaction_records, core_ln::archive::native_transaction},
};
use bitcoin::{Transaction, Txid, consensus::deserialize, hashes::Hash as _};
use clams_bitcoin::archive::BitcoinArchiveRecord;
use clams_storage_sqlite::HistoryEntry;
use std::{
    cmp::Reverse,
    collections::{BTreeMap, BinaryHeap, HashMap, HashSet},
};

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
        for (position, entry) in taken {
            let (decoded, rows) = self.decode_row(position, &entry)?;
            block.insert(entry.txid.to_byte_array(), entry.txid);
            self.retained
                .entry(entry.txid)
                .or_insert_with(|| Archived {
                    transaction: decoded,
                    height,
                    records: Vec::new(),
                })
                .records
                .push((position, rows));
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
        let members = ids.iter().copied().collect::<HashSet<_>>();
        let mut waiting = HashMap::<Txid, usize>::new();
        let mut children = HashMap::<Txid, Vec<Txid>>::new();
        for child in &ids {
            let parents = self.in_block_parents(*child, &members)?;
            waiting.insert(*child, parents.len());
            for parent in parents {
                children.entry(parent).or_default().push(*child);
            }
        }
        let mut ready = ids
            .iter()
            .filter(|id| waiting.get(*id) == Some(&0))
            .map(|id| Reverse(id.to_byte_array()))
            .collect::<BinaryHeap<_>>();
        let mut ordered = Vec::with_capacity(ids.len());
        while let Some(Reverse(key)) = ready.pop() {
            let id = Txid::from_byte_array(key);
            ordered.push(id);
            for child in children.remove(&id).unwrap_or_default() {
                let Some(count) = waiting.get_mut(&child) else {
                    return Err(invalid("archived block lost a transaction"));
                };
                *count = count.saturating_sub(1);
                if *count == 0 {
                    ready.push(Reverse(child.to_byte_array()));
                }
            }
        }
        if ordered.len() == ids.len() {
            Ok(ordered)
        } else {
            Err(invalid(
                "archived block transactions spend each other in a cycle",
            ))
        }
    }

    fn in_block_parents(
        &self,
        child: Txid,
        ids: &HashSet<Txid>,
    ) -> Result<Vec<Txid>, ProjectionError> {
        let Some(archived) = self.retained.get(&child) else {
            return Err(invalid("archived block lost a transaction"));
        };
        let mut parents = archived
            .transaction
            .input
            .iter()
            .map(|input| input.previous_output.txid)
            .filter(|parent| *parent != child && ids.contains(parent))
            .collect::<Vec<_>>();
        parents.sort_by_key(|id| id.to_byte_array());
        parents.dedup();
        Ok(parents)
    }
}
