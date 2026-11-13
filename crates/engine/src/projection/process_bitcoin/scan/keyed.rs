#![doc = r" A scan restricted to chosen transactions, each read from every source by key instead of walking the history."]

use super::{Scan, block::TakenBlock, invalid};
use crate::ProjectionError;
use bitcoin::Txid;
use std::collections::{BTreeMap, BTreeSet};

use super::ArchivedTransaction;

impl Scan<'_> {
    #[doc = r" Restricts the scan to the archived transactions among `txids`, read by key in height order, and counts"]
    #[doc = r" every history row as read so the sources report the records of the whole archive."]
    pub(in crate::projection::process_bitcoin) fn select(
        &mut self,
        txids: &BTreeSet<Txid>,
    ) -> Result<(), ProjectionError> {
        let mut blocks = BTreeMap::<u32, BTreeSet<Txid>>::new();
        for txid in txids {
            if let Some(height) = self.height_of(*txid)? {
                blocks.entry(height).or_default().insert(*txid);
            }
        }
        for source in &mut self.sources {
            source.count_rows()?;
        }
        self.selection = Some(blocks);
        Ok(())
    }

    fn height_of(&self, txid: Txid) -> Result<Option<u32>, ProjectionError> {
        for source in &self.sources {
            if let Some(entry) = source.lookup(txid)? {
                return Ok(Some(entry.height));
            }
        }
        Ok(None)
    }

    #[doc = r" Removes and returns the rows of the lowest selected block from every source that holds them."]
    pub(super) fn take_selected(&mut self) -> Result<Option<TakenBlock>, ProjectionError> {
        let Some(selection) = self.selection.as_mut() else {
            return Err(invalid("scan has no selected transactions"));
        };
        let Some((height, txids)) = selection.pop_first() else {
            return Ok(None);
        };
        let mut taken = Vec::new();
        for txid in txids {
            for (position, source) in self.sources.iter().enumerate() {
                if let Some(entry) = source.lookup(txid)? {
                    taken.push((position, entry));
                }
            }
        }
        Ok(Some((height, taken)))
    }

    #[doc = r" The transactions the node sources of the scan hold or name."]
    pub(in crate::projection::process_bitcoin) fn node_transactions(
        &self,
    ) -> Result<BTreeSet<Txid>, ProjectionError> {
        let mut found = BTreeSet::new();
        for source in self.sources.iter().filter(|source| source.is_node()) {
            found.extend(source.node_transactions()?);
        }
        Ok(found)
    }

    #[doc = r" Which of `candidates` some source holds or names: by its archive row, a funding or closing target or an LND channel row."]
    pub(in crate::projection::process_bitcoin) fn known(
        &self,
        candidates: impl Iterator<Item = Txid>,
    ) -> Result<BTreeSet<Txid>, ProjectionError> {
        let named = self.named();
        let mut known = BTreeSet::new();
        for txid in candidates {
            if self.held(txid)? || named.contains_key(&txid.to_string()) {
                known.insert(txid);
            }
        }
        Ok(known)
    }

    fn named(&self) -> BTreeMap<String, Txid> {
        let mut named = BTreeMap::new();
        for source in &self.sources {
            named.extend(source.named_transactions());
        }
        named
    }

    #[doc = r" The groups of the transactions the LND channel rows or the funding and closing applications name"]
    #[doc = r" that no source archive holds, in transaction id text order, among `only` when given. They are planned"]
    #[doc = r" from policy alone."]
    pub(in crate::projection::process_bitcoin) fn unheld(
        &mut self,
        only: Option<&BTreeSet<Txid>>,
    ) -> Result<Vec<ArchivedTransaction>, ProjectionError> {
        let mut groups = Vec::new();
        for txid in self.named().into_values() {
            if only.is_some_and(|only| !only.contains(&txid)) {
                continue;
            }
            if !self.held(txid)? {
                groups.push(self.detached(txid)?);
            }
        }
        Ok(groups)
    }
}
